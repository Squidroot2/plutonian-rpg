"""Build the four-stage underground Worm Nest interior visual and collision geometry."""

import math
import random

import bmesh
import bpy
from asset_helpers import box, cone, ico, material

SOLID_PREFIX = 'Worm nest interior solid '
TRIM_PREFIX = 'Worm nest interior trim '

FLOOR_THICKNESS = 0.6
FLOOR_MIN_Y = -FLOOR_THICKNESS
WALL_THICKNESS = 1.0
CEILING_THICKNESS = 0.8
DOOR_OVERLAP = 0.25


def _solid_box(name, x0, x1, y0, y1, z0, z1, mat, solids):
    """Spawn a solid closed prism in Bevy-local bounds (x, y, z) and record it for collision."""
    cx = (x0 + x1) * 0.5
    cy = (y0 + y1) * 0.5
    cz = (z0 + z1) * 0.5
    sx = x1 - x0
    sy = y1 - y0
    sz = z1 - z0
    full_name = f'{SOLID_PREFIX}{name}'
    obj = box(full_name, (cx, -cz, cy), (sx, sz, sy), mat)
    solids.add(obj.name)
    return obj


def _room_shell(prefix, x0, x1, z0, z1, ceiling_y, mats, solids):
    """Add solid overlapping floor and thick faceted ceiling slab for one room."""
    basalt, _ice, frost, slate = mats
    _solid_box(
        f'{prefix} floor',
        x0 - DOOR_OVERLAP,
        x1 + DOOR_OVERLAP,
        FLOOR_MIN_Y,
        0.0,
        z0 - DOOR_OVERLAP,
        z1 + DOOR_OVERLAP,
        slate,
        solids,
    )
    _solid_box(
        f'{prefix} ceiling',
        x0 - WALL_THICKNESS,
        x1 + WALL_THICKNESS,
        ceiling_y,
        ceiling_y + CEILING_THICKNESS,
        z0 - WALL_THICKNESS,
        z1 + WALL_THICKNESS,
        basalt,
        solids,
    )
    # Visual-only frost trim strips along floor edges keep room bounds readable in low light.
    width = x1 - x0
    depth = z1 - z0
    if width >= 5.0 and depth >= 6.0:
        for side in (-1, 1):
            edge_x = (x0 + x1) * 0.5 + side * (width * 0.5 - 0.35)
            box(
                f'{TRIM_PREFIX}{prefix} floor seam {side}',
                (edge_x, -(z0 + z1) * 0.5, 0.008),
                (0.11, max(1.0, depth - 1.2), 0.016),
                frost,
            )


def _wall_x(name, x_inner, outward_sign, y_top, z0, z1, mat, solids):
    """Build a solid Z-running wall whose inner playable face sits at x_inner."""
    if outward_sign < 0:
        x0, x1 = x_inner - WALL_THICKNESS, x_inner
    else:
        x0, x1 = x_inner, x_inner + WALL_THICKNESS
    return _solid_box(name, x0, x1, FLOOR_MIN_Y, y_top, z0, z1, mat, solids)


def _wall_z(name, z_inner, outward_sign, y_top, x0, x1, mat, solids):
    """Build a solid X-running wall whose inner playable face sits at z_inner."""
    if outward_sign < 0:
        z0, z1 = z_inner - WALL_THICKNESS, z_inner
    else:
        z0, z1 = z_inner, z_inner + WALL_THICKNESS
    return _solid_box(name, x0, x1, FLOOR_MIN_Y, y_top, z0, z1, mat, solids)


def _build_vestibule(mats, solids):
    basalt, ice, _frost, _ = mats
    _room_shell('Vestibule', -4.5, 4.5, -10.0, 2.5, 4.8, mats, solids)
    _wall_x('Vestibule west wall', -4.5, -1, 5.2, -10.5, 3.0, basalt, solids)
    _wall_x('Vestibule east wall', 4.5, 1, 5.2, -10.5, 3.0, ice, solids)
    _wall_z('Vestibule south wall', 2.5, 1, 5.2, -5.0, 5.0, basalt, solids)
    # Shoulder walls framing the 5.6 m entry into the narrow burrow gallery.
    _wall_z('Vestibule north-west shoulder', -10.0, -1, 5.2, -5.0, -2.8, ice, solids)
    _wall_z('Vestibule north-east shoulder', -10.0, -1, 5.2, 2.8, 5.0, ice, solids)


def _build_burrow_gallery(mats, solids):
    basalt, ice, _frost, _ = mats
    _room_shell('Burrow gallery', -2.8, 2.8, -26.0, -10.0, 4.2, mats, solids)
    # West wall leaves an opening into the ambush alcove at z in [-18.5, -13.5].
    _wall_x('Burrow gallery west-south wall', -2.8, -1, 4.6, -13.5, -9.8, basalt, solids)
    _wall_x('Burrow gallery west-north wall', -2.8, -1, 4.6, -26.2, -18.5, ice, solids)
    # East wall leaves an opening into the side pocket at z in [-23.5, -16.5].
    _wall_x('Burrow gallery east-south wall', 2.8, 1, 4.6, -16.5, -9.8, ice, solids)
    _wall_x('Burrow gallery east-north wall', 2.8, 1, 4.6, -26.2, -23.5, basalt, solids)

    # Stage 2a: West dark ambush alcove (Centiworm ambush spot).
    _room_shell('West alcove', -6.2, -2.8, -18.5, -13.5, 3.8, mats, solids)
    _wall_x('West alcove back wall', -6.2, -1, 4.2, -19.0, -13.0, basalt, solids)
    _wall_z('West alcove south wall', -13.5, 1, 4.2, -6.5, -2.6, basalt, solids)
    _wall_z('West alcove north wall', -18.5, -1, 4.2, -6.5, -2.6, ice, solids)

    # Stage 2b: East side pocket.
    _room_shell('Side pocket', 2.8, 9.2, -23.5, -16.5, 4.2, mats, solids)
    _wall_x('Side pocket back wall', 9.2, 1, 4.6, -24.0, -16.0, ice, solids)
    _wall_z('Side pocket south wall', -16.5, 1, 4.6, 2.6, 9.5, basalt, solids)
    _wall_z('Side pocket north wall', -23.5, -1, 4.6, 2.6, 9.5, ice, solids)


def _build_vaulted_cavern(mats, solids):
    basalt, ice, _frost, _ = mats
    _room_shell('Vaulted cavern', -8.0, 8.0, -42.0, -26.0, 7.8, mats, solids)
    _wall_z('Vaulted cavern south-west shoulder', -26.0, 1, 8.0, -8.5, -2.8, ice, solids)
    _wall_z('Vaulted cavern south-east shoulder', -26.0, 1, 8.0, 2.8, 8.5, basalt, solids)
    _wall_z('Vaulted cavern north wall', -42.0, -1, 8.2, -8.5, 8.5, basalt, solids)
    _wall_x('Vaulted cavern east wall', 8.0, 1, 8.2, -42.5, -25.5, ice, solids)
    # West wall leaves a 6.0 m portal at z in [-37.0, -31.0] into the occluded approach bend.
    _wall_x('Vaulted cavern west-south wall', -8.0, -1, 8.2, -31.0, -25.5, basalt, solids)
    _wall_x('Vaulted cavern west-north wall', -8.0, -1, 8.2, -42.5, -37.0, ice, solids)
    # Header above the west portal to keep cavern scale distinct from the approach bend.
    _solid_box('Vaulted west portal header', -8.8, -7.8, 4.8, 8.2, -37.2, -30.8, basalt, solids)


def _build_approach_and_brood_chamber(mats, solids):
    basalt, ice, _frost, _ = mats
    # Stage 4a: West leg of occluded approach bend.
    _room_shell('Approach bend', -19.0, -8.0, -37.0, -31.0, 4.8, mats, solids)
    _wall_z('Approach bend south wall', -31.0, 1, 5.4, -19.5, -7.8, basalt, solids)
    _wall_z('Approach bend north-east wall', -37.0, -1, 5.4, -13.0, -7.8, ice, solids)
    _wall_x('Approach bend west wall', -19.0, -1, 5.8, -45.5, -30.5, basalt, solids)

    # Reveal throat turning north into the Broodmother chamber.
    _room_shell('Reveal throat', -19.0, -13.0, -45.0, -37.0, 5.4, mats, solids)
    # Sightline-critical solid bastion blocking all early rays from the vaulted cavern & east bend.
    _solid_box('Approach bastion', -13.0, -8.0, FLOOR_MIN_Y, 8.6, -45.0, -37.0, basalt, solids)

    # Stage 4b: Towering Broodmother chamber.
    _room_shell('Brood chamber', -27.0, -5.0, -65.0, -45.0, 8.2, mats, solids)
    _wall_z('Brood chamber south-west shoulder', -45.0, 1, 8.6, -27.5, -19.0, ice, solids)
    _wall_z('Brood chamber south-east shoulder', -45.0, 1, 8.6, -13.0, -4.5, basalt, solids)
    _wall_x('Brood chamber west wall', -27.0, -1, 8.6, -65.5, -44.5, basalt, solids)
    _wall_x('Brood chamber east wall', -5.0, 1, 8.6, -65.5, -44.5, ice, solids)
    _wall_z('Brood chamber north wall', -65.0, -1, 8.6, -27.5, -4.5, basalt, solids)
    # Header above the reveal throat entrance into the tall brood chamber.
    _solid_box('Brood reveal header', -19.2, -12.8, 5.4, 8.6, -45.5, -44.3, basalt, solids)


def _add_return_shaft_trim(ice, frost, basalt, sky_glow):
    """Build the upward ice chimney collar and luminous frost rim over the vestibule exit."""
    cx, cz = 0.0, 1.85
    segments = 10
    rings = [
        (1.55, 0.0),
        (1.30, 1.15),
        (1.15, 2.55),
        (1.05, 4.45),
        (0.98, 5.05),
    ]
    vertices = []
    for radius, height in rings:
        for seg in range(segments):
            angle = math.tau * seg / segments
            # Leave a clear opening on the north side (-Z, sin < 0 -> y < 0 in Bevy Z, Blender +Y)
            # at the floor so the return prompt sits cleanly at the base.
            r = radius * (1.06 if seg % 2 == 0 else 0.94)
            x = cx + math.cos(angle) * r
            z = cz + math.sin(angle) * r
            if height < 0.5 and math.sin(angle) < -0.2:
                z = min(z, 2.2)
            vertices.append((x, -z, height))
    faces = []
    for row in range(len(rings) - 1):
        for seg in range(segments):
            nxt = (seg + 1) % segments
            # Keep the lowest front doorway panels open on the north-facing arc.
            if row == 0 and math.sin(math.tau * (seg + 0.5) / segments) < -0.45:
                continue
            a = row * segments + seg
            b = row * segments + nxt
            c = (row + 1) * segments + nxt
            d = (row + 1) * segments + seg
            faces.append((a, b, c, d))

    mesh_data = bpy.data.meshes.new(f'{TRIM_PREFIX}return shaft')
    mesh_data.from_pydata(vertices, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh_data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_data)
    bm.free()
    mesh_data.update()
    for mat in (ice, frost, basalt, sky_glow):
        mesh_data.materials.append(mat)
    for poly in mesh_data.polygons:
        if poly.center.z > 3.2:
            poly.material_index = 3
        elif poly.center.z > 1.4:
            poly.material_index = 1
        else:
            poly.material_index = 0
    obj = bpy.data.objects.new(f'{TRIM_PREFIX}return shaft', mesh_data)
    bpy.context.collection.objects.link(obj)


def _add_cave_trim(ice, frost, basalt, amber_resin, rng):
    """Add perimeter facets, high ceiling stalactites, and rear brood-nest framing."""
    # Perimeter wall facets & buttresses (kept close to walls so corridors stay unobstructed).
    wall_ribs = [
        # Vestibule corners
        (-4.15, -3.5, 2.3, (0.7, 1.3, 4.6), 0.15, ice),
        (4.15, -3.5, 2.3, (0.7, 1.3, 4.6), -0.15, basalt),
        (-4.15, -8.5, 2.3, (0.7, 1.4, 4.6), -0.12, basalt),
        (4.15, -8.5, 2.3, (0.7, 1.4, 4.6), 0.12, ice),
        # Burrow gallery ribs
        (-2.55, -11.8, 2.0, (0.45, 0.9, 4.0), 0.1, frost),
        (2.55, -13.5, 2.0, (0.45, 0.9, 4.0), -0.1, ice),
        (2.55, -25.0, 2.0, (0.45, 0.9, 4.0), 0.1, frost),
        (-2.55, -22.0, 2.0, (0.45, 0.9, 4.0), -0.1, ice),
        # Vaulted cavern outer corners (outside [-6.5, 6.5] x [-40.5, -27.5] flight envelope)
        (-7.4, -27.0, 3.8, (1.1, 1.2, 7.6), 0.28, ice),
        (7.4, -27.0, 3.8, (1.1, 1.2, 7.6), -0.28, basalt),
        (-7.4, -41.0, 3.8, (1.1, 1.2, 7.6), -0.25, frost),
        (7.4, -41.0, 3.8, (1.1, 1.2, 7.6), 0.25, ice),
        # Brood chamber corner monoliths framing the rear nest
        (-25.8, -63.8, 4.0, (1.8, 1.8, 8.0), 0.35, ice),
        (-6.2, -63.8, 4.0, (1.8, 1.8, 8.0), -0.35, ice),
        (-25.8, -46.2, 4.0, (1.6, 1.6, 8.0), -0.22, basalt),
        (-6.2, -46.2, 4.0, (1.6, 1.6, 8.0), 0.22, basalt),
    ]
    for idx, (bx, bz, by, scale, yaw, mat) in enumerate(wall_ribs, start=1):
        rib = ico(f'{TRIM_PREFIX}wall facet {idx}', (bx, -bz, by), scale, mat, 1)
        rib.rotation_euler.z = yaw

    # High ceiling ice needles (only in tall vaults >= 7.8 m, tips stay >= 5.6 m above floor).
    stalactites = [
        (-5.2, -29.0, 7.8, 0.42, 1.8),
        (5.5, -31.5, 7.8, 0.48, 2.0),
        (4.8, -38.8, 7.8, 0.45, 1.9),
        (-22.0, -56.0, 8.2, 0.60, 2.3),
        (-10.0, -55.0, 8.2, 0.55, 2.1),
        (-20.5, -62.0, 8.2, 0.65, 2.4),
        (-11.5, -62.0, 8.2, 0.65, 2.4),
    ]
    for idx, (sx, sz, ceil_y, radius, depth) in enumerate(stalactites, start=1):
        spike = cone(
            f'{TRIM_PREFIX}ceiling shard {idx}',
            (sx, -sz, ceil_y - depth * 0.45),
            radius,
            depth,
            frost if idx % 2 else ice,
            top=0.05,
        )
        spike.rotation_euler = (math.pi + rng.uniform(-0.1, 0.1), rng.uniform(-0.1, 0.1), 0.0)

    # Rear brood-wall amber resin clusters framing the Broodmother's nest mound at z = -64.4.
    for idx, (ax, ay, sz) in enumerate(
        ((-18.5, 1.3, 0.45), (-16.0, 1.9, 0.65), (-13.5, 1.3, 0.45)),
        start=1,
    ):
        ico(
            f'{TRIM_PREFIX}brood amber cluster {idx}',
            (ax, 64.4, ay),
            (sz, 0.35, sz * 1.25),
            amber_resin,
            1,
        )

    # Subtle frost floor-threshold ribs at doorways so each stage transition reads clearly.
    for idx, (tx, tz, width) in enumerate(
        (
            (0.0, -10.0, 5.2),
            (0.0, -26.0, 5.2),
            (-8.0, -34.0, 0.3),
            (-16.0, -45.0, 5.6),
        ),
        start=1,
    ):
        size = (0.28, 5.6, 0.024) if width < 1.0 else (width, 0.28, 0.024)
        box(f'{TRIM_PREFIX}threshold marker {idx}', (tx, -tz, 0.012), size, frost)


def build():
    """Build the four-stage Worm Nest interior and return the set of solid collider names."""
    basalt = material('Dark ice basalt', (0.068, 0.090, 0.130))
    ice = material('Blue graphite ice', (0.105, 0.180, 0.255), metal=0.18)
    frost = material('Rim frost seams', (0.22, 0.35, 0.45), metal=0.12)
    slate = material('Cavern floor slate', (0.095, 0.145, 0.195), metal=0.10)
    sky_glow = material('Shaft sky frost', (0.30, 0.58, 0.84), emission=1.2)
    amber_resin = material('Brood amber resin', (0.95, 0.46, 0.14), emission=2.2)

    mats = (basalt, ice, frost, slate)
    solids = set()
    rng = random.Random(396)

    _build_vestibule(mats, solids)
    _build_burrow_gallery(mats, solids)
    _build_vaulted_cavern(mats, solids)
    _build_approach_and_brood_chamber(mats, solids)
    _add_return_shaft_trim(ice, frost, basalt, sky_glow)
    _add_cave_trim(ice, frost, basalt, amber_resin, rng)
    return solids
