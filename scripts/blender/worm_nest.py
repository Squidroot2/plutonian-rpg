"""Build the hidden western worm nest cove, its screening spur, burrow mounds, and scout cache."""

import math
import random

import bmesh
import bpy
from asset_helpers import box, cone, ico
from mathutils import Vector
from perimeter import mesh

SOLID_PREFIX = 'Worm nest solid '
TRIM_PREFIX = 'Worm nest trim '

# Bevy coordinates for the 3 escarpments relocated to frame the hollow before the canyon
# and its northern shoulder instead of plugging the middle of the western shelf.
ESCARPMENT_MOVES = {
    'Ice escarpment.048': (-29.0, 60.5, 1.20),
    'Ice escarpment.056': (-45.5, 51.0, 1.20),
    'Ice escarpment.015': (-50.5, 80.5, 1.20),
}

# (Bevy x, Bevy z, outer radius, rim height, yaw_deg)
BURROW_SITES = (
    (-123.0, -77.0, 2.5, 1.45, 25.0),
    (-125.0, -86.5, 2.7, 1.60, -15.0),
    (-116.5, -91.5, 2.6, 1.50, -75.0),
    (-107.5, -89.0, 2.4, 1.35, -130.0),
    (-110.0, -74.5, 2.3, 1.30, 110.0),
)

CENTRAL_ROCK_SITE = (-113.5, -82.5)
SCOUT_CRATE_SITE = (-121.5, -82.5)
SCOUT_LANTERN_SITE = (-120.85, -83.25)
SURFACE_ENTRANCE_SITE = (-125.5, -81.5)
SURFACE_RETURN_SITE = (-123.2, -81.5)

# West to east in Bevy coordinates: x, south foot z, crest z, north foot z, crest y.
# The eastern tip lets explorers round the ridge on the way west from the core trail.
SOUTH_RIDGE_PROFILES = (
    (-47.0, -43.0, -46.0, -48.0, 4.5),
    (-42.0, -42.0, -46.5, -49.0, 7.0),
    (-36.0, -41.0, -46.0, -49.0, 6.2),
    (-30.0, -40.5, -44.0, -48.0, 7.4),
    (-24.0, -41.5, -45.0, -48.5, 5.5),
    (-19.0, -43.0, -46.0, -49.0, 5.7),
    (-15.0, -45.0, -46.5, -48.0, 4.5),
    (-12.5, -46.0, -47.0, -47.5, 0.6),
)


# North to south, a spur standing in front of the canyon mouth at the back of the old hollow.
# Explorers only find the way through by walking up to the west wall and looking behind it.
CANYON_SPUR_PROFILES = (
    ((-52.6, -80.5), (-55.0, -80.5), (-57.4, -80.5), 9.0),
    ((-52.4, -77.0), (-54.6, -77.0), (-56.8, -77.0), 7.8),
    ((-52.8, -73.5), (-55.0, -73.3), (-57.0, -73.3), 8.4),
    ((-53.8, -70.6), (-55.4, -70.2), (-57.1, -70.0), 6.2),
    ((-55.4, -68.6), (-56.1, -68.4), (-56.8, -68.3), 2.6),
)

OUTER_SHELF = f'{SOLID_PREFIX}outer shelf'
# West of the ice shelf: x extent in meters, and the offset and length along the shelf's slope.
OUTER_SHELF_X = (-150.0, -72.0)
OUTER_SHELF_SLOPE_OFFSET = 34.0
OUTER_SHELF_LENGTH = 72.0


def is_worm_nest(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_worm_nest(obj.name):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)


def reposition_escarpments():
    for name, location in ESCARPMENT_MOVES.items():
        obj = bpy.data.objects.get(name)
        if obj is not None:
            obj.location = location


def outer_shelf(ice):
    """Continue the ice shelf west on the same inclined plane, under the canyon and cove."""
    shelf = bpy.data.objects['Ice shelf']
    low, high = OUTER_SHELF_X
    tilt = shelf.rotation_euler.to_matrix()
    offset = tilt @ Vector((0, OUTER_SHELF_SLOPE_OFFSET, 0))
    center = shelf.location + offset
    zs = [vertex.co.z for vertex in shelf.data.vertices]
    obj = box(
        OUTER_SHELF,
        ((low + high) / 2, center.y, center.z),
        (high - low, OUTER_SHELF_LENGTH, max(zs) - min(zs)),
        ice,
    )
    obj.rotation_euler = shelf.rotation_euler
    bpy.context.view_layer.update()
    return obj


def _shelf_height(shelf, inv, down, x, y):
    hit, loc, _, _ = shelf.ray_cast(inv @ Vector((x, y, 20.0)), down)
    if not hit:
        raise RuntimeError(f'Worm nest point ({x:.2f}, {y:.2f}) missed the outer shelf')
    return (shelf.matrix_world @ loc).z


def _ridge(name, profiles, materials):
    """Loft a continuous faceted ridge; each section runs from its near foot to its far foot.

    A section is (foot, crest, foot, crest height), with feet and crest as Bevy (x, z).
    """
    vertices = []
    for near, crest, far, height in profiles:
        near, crest, far = Vector(near), Vector(crest), Vector(far)
        for point, y in (
            (near, -0.8),
            (near.lerp(crest, 0.40), height * 0.58),
            (crest, height),
            (far.lerp(crest, 0.50), height * 0.73),
            (far, -0.8),
        ):
            vertices.append((point.x, y, point.y))

    width = 5
    faces = [tuple(range(width))]
    for start in range(0, len(vertices) - width, width):
        for side in range(width):
            a = start + side
            b = start + (side + 1) % width
            faces.extend([(a, a + width, b), (b, a + width, b + width)])
    faces.append(tuple(reversed(range(len(vertices) - width, len(vertices)))))
    ridge = mesh(f'{SOLID_PREFIX}{name}', vertices, faces, materials)
    for face in ridge.data.polygons[1:-1]:
        segment, facet = divmod(face.index - 1, width * 2)
        face.material_index = (facet // 2 + segment % 2) % len(materials)


def _burrow_mound(name, cx, cy, gz, radius, height, yaw_deg, materials, rng):
    segments = 10
    yaw = math.radians(yaw_deg)
    # Profile from outer skirt -> mid slope -> jagged crest -> inner throat -> recessed floor.
    rings = [
        (radius, -0.18, 0.14),
        (radius * 0.72, height * 0.56, 0.16),
        (radius * 0.48, height, 0.22),
        (radius * 0.34, height * 0.42, 0.10),
        (radius * 0.24, -0.22, 0.05),
    ]
    vertices = []
    for ring_idx, (r_base, z_base, jitter) in enumerate(rings):
        for seg in range(segments):
            angle = math.tau * seg / segments + yaw
            # Dip one side slightly to suggest a worm-entry lip facing into the nest.
            lip = 0.68 if ring_idx in (1, 2) and math.cos(angle - yaw) > 0.35 else 1.0
            r = r_base * (1.0 + rng.uniform(-jitter, jitter))
            z = gz + z_base * lip + rng.uniform(-0.06, 0.08) * (1 if ring_idx in (1, 2) else 0)
            vertices.append((cx + math.cos(angle) * r, cy + math.sin(angle) * r, z))

    faces = []
    for row in range(len(rings) - 1):
        for seg in range(segments):
            nxt = (seg + 1) % segments
            a = row * segments + seg
            b = row * segments + nxt
            c = (row + 1) * segments + nxt
            d = (row + 1) * segments + seg
            faces.append((a, b, c, d))
    # Cap the recessed inner floor so the mesh is watertight.
    inner_start = (len(rings) - 1) * segments
    faces.append(tuple(range(inner_start, inner_start + segments)))

    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    for mat in materials:
        mesh.materials.append(mat)
    for face in mesh.polygons:
        if face.index >= (len(rings) - 2) * segments:
            face.material_index = 2  # Dark basalt throat
        elif face.index >= segments:
            face.material_index = 1 if face.index % 3 == 0 else 0
        else:
            face.material_index = 0
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def _descent_burrow(shelf, inv, down, materials, rng):
    """Build the recognizable ice-burrow entrance at the back of the cove without creating a fall trap."""
    bx, bz = SURFACE_ENTRANCE_SITE
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    segments = 12
    outer_r = 2.35
    rings = [
        (outer_r, -0.14, 0.12),
        (outer_r * 0.78, 1.05, 0.14),
        (outer_r * 0.62, 2.05, 0.16),
        (outer_r * 0.54, 0.65, 0.08),
        # Keep the innermost pit floor slightly above shelf height (gz) so the
        # dark basalt throat floor renders cleanly and sits above the shelf collision.
        (outer_r * 0.50, 0.04, 0.04),
    ]
    vertices = []
    for ring_idx, (r_base, z_base, jitter) in enumerate(rings):
        for seg in range(segments):
            angle = math.tau * seg / segments
            # Keep the east lip (+X, angle ~ 0) low and tucked deterministically away
            # from the `worm_nest_exit` landing (-123.2, -81.5) in catalog.area.ron
            # so RNG shifts never block approach.
            east_open = max(0.0, math.cos(angle))
            if ring_idx in (1, 2):
                rim_scale = 1.0 - 0.84 * (east_open**1.4)
            elif ring_idx == 3:
                rim_scale = 1.0 - 0.72 * east_open
            else:
                rim_scale = 1.0
            east_tuck = 1.0 - 0.22 * (east_open**1.4) if ring_idx in (0, 1, 2) else 1.0
            r_jitter = 0.0 if east_open > 0.35 else rng.uniform(-jitter, jitter)
            r = r_base * east_tuck * (1.0 + r_jitter)
            z_jitter = rng.uniform(-0.07, 0.10) * (
                1 if ring_idx in (1, 2) and east_open < 0.5 else 0
            )
            z = gz + z_base * rim_scale + z_jitter
            vertices.append((cx + math.cos(angle) * r, cy + math.sin(angle) * r, z))

    faces = []
    for row in range(len(rings) - 1):
        for seg in range(segments):
            nxt = (seg + 1) % segments
            a = row * segments + seg
            b = row * segments + nxt
            c = (row + 1) * segments + nxt
            d = (row + 1) * segments + seg
            faces.append((a, b, c, d))
    inner_start = (len(rings) - 1) * segments
    faces.append(tuple(range(inner_start, inner_start + segments)))

    mesh_data = bpy.data.meshes.new(f'{SOLID_PREFIX}descent burrow')
    mesh_data.from_pydata(vertices, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh_data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_data)
    bm.free()
    mesh_data.update()
    for mat in materials:
        mesh_data.materials.append(mat)
    for face in mesh_data.polygons:
        if face.index >= (len(rings) - 2) * segments:
            face.material_index = 2  # Dark basalt throat & capped floor
        elif face.index >= segments and face.index % 3 == 0:
            face.material_index = 1  # Rim frost seams
        else:
            face.material_index = 0
    obj = bpy.data.objects.new(f'{SOLID_PREFIX}descent burrow', mesh_data)
    bpy.context.collection.objects.link(obj)

    # Frame the west/north/south hood with jagged frost shards; keep the east sector clear.
    for idx, angle_deg in enumerate((75.0, 118.0, 158.0, 202.0, 245.0, 285.0), start=1):
        angle = math.radians(angle_deg)
        sx = cx + math.cos(angle) * (outer_r * 0.66)
        sy = cy + math.sin(angle) * (outer_r * 0.66)
        sz = _shelf_height(shelf, inv, down, sx, sy)
        shard_h = rng.uniform(1.1, 1.55)
        shard = cone(
            f'{TRIM_PREFIX}descent shard {idx}',
            (sx, sy, sz + 1.15 + shard_h * 0.30),
            rng.uniform(0.18, 0.27),
            shard_h,
            materials[1],
        )
        shard.rotation_euler = (
            -math.sin(angle) * 0.28 + rng.uniform(-0.12, 0.12),
            math.cos(angle) * 0.28 + rng.uniform(-0.12, 0.12),
            0.0,
        )
    return obj


def build():
    clear()
    bpy.context.view_layer.update()
    ice = bpy.data.materials['Blue graphite ice']
    shelf = outer_shelf(ice)
    inv = shelf.matrix_world.inverted()
    down = inv.to_3x3() @ Vector((0, 0, -1))

    frost = bpy.data.materials['Rim frost seams']
    basalt = bpy.data.materials['Basalt']
    crate_mat = bpy.data.materials['Shelter enamel green']
    frame_mat = bpy.data.materials['Shelter graphite frame']
    stripe_mat = bpy.data.materials['Shelter aisle edging']
    amber = bpy.data.materials['Amber habitation']
    rng = random.Random(310)

    # Screen the old hollow from settlement cameras.
    south_ridge = [
        ((x, south), (x, crest), (x, north), height)
        for x, south, crest, north, height in SOUTH_RIDGE_PROFILES
    ]
    _ridge('south ridge', south_ridge, (basalt, ice, frost))
    _ridge('canyon spur', CANYON_SPUR_PROFILES, (basalt, ice, frost))

    for index, (bx, bz, radius, height, yaw_deg) in enumerate(BURROW_SITES, start=1):
        cx, cy = bx, -bz
        gz = _shelf_height(shelf, inv, down, cx, cy)
        _burrow_mound(
            f'{SOLID_PREFIX}burrow mound {index}',
            cx,
            cy,
            gz,
            radius,
            height,
            yaw_deg,
            (ice, frost, basalt),
            rng,
        )
        # Decorative frost needles around the burrow lip.
        for shard_idx in range(3):
            angle = math.radians(yaw_deg) + (shard_idx - 1) * 1.15 + rng.uniform(-0.2, 0.2)
            sx = cx + math.cos(angle) * (radius * 0.60)
            sy = cy + math.sin(angle) * (radius * 0.60)
            sz = _shelf_height(shelf, inv, down, sx, sy)
            shard_h = rng.uniform(0.9, 1.35)
            shard = cone(
                f'{TRIM_PREFIX}ice shard {index}_{shard_idx}',
                (sx, sy, sz + height * 0.45 + shard_h * 0.35),
                rng.uniform(0.16, 0.25),
                shard_h,
                frost,
            )
            shard.rotation_euler = (rng.uniform(-0.35, 0.35), rng.uniform(-0.35, 0.35), 0.0)

    # Central faceted rock pillar for kiting and line-of-sight breaks.
    rx, ry = CENTRAL_ROCK_SITE[0], -CENTRAL_ROCK_SITE[1]
    rz = _shelf_height(shelf, inv, down, rx, ry)
    rock = ico(f'{SOLID_PREFIX}central rock', (rx, ry, rz + 0.65), (1.35, 1.25, 1.10), basalt, 1)
    rock.data.materials.append(frost)
    for vertex in rock.data.vertices:
        vertex.co.x *= rng.uniform(0.84, 1.12)
        vertex.co.y *= rng.uniform(0.84, 1.12)
    rock.data.update()
    for poly in rock.data.polygons:
        if poly.normal.z > 0.35:
            poly.material_index = 1

    # Abandoned scout supply crate and fallen lantern at the far back of the nest.
    kx, ky = SCOUT_CRATE_SITE[0], -SCOUT_CRATE_SITE[1]
    kz = _shelf_height(shelf, inv, down, kx, ky)
    crate = box(f'{SOLID_PREFIX}scout crate', (kx, ky, kz + 0.26), (1.05, 0.76, 0.58), crate_mat)
    crate.rotation_euler = (0.08, -0.10, 0.32)
    crate_rot = crate.rotation_euler.to_matrix()
    lid_offset = crate_rot @ Vector((0.0, 0.0, 0.27))
    lid = box(
        f'{TRIM_PREFIX}scout crate lid',
        (kx + lid_offset.x, ky + lid_offset.y, kz + 0.26 + lid_offset.z),
        (1.10, 0.81, 0.09),
        frame_mat,
    )
    lid.rotation_euler = crate.rotation_euler
    for side in (-1, 1):
        latch_offset = crate_rot @ Vector((side * 0.28, -0.39, 0.20))
        latch = box(
            f'{TRIM_PREFIX}scout crate latch {side}',
            (kx + latch_offset.x, ky + latch_offset.y, kz + 0.26 + latch_offset.z),
            (0.09, 0.05, 0.12),
            stripe_mat,
        )
        latch.rotation_euler = crate.rotation_euler

    lx, ly = SCOUT_LANTERN_SITE[0], -SCOUT_LANTERN_SITE[1]
    lz = _shelf_height(shelf, inv, down, lx, ly)
    base = cone(f'{TRIM_PREFIX}scout lantern base', (lx, ly, lz + 0.08), 0.16, 0.14, basalt, 0.09)
    base.rotation_euler = (0.38, 0.18, 0.2)
    crystal = ico(
        f'{TRIM_PREFIX}scout lantern crystal', (lx, ly - 0.06, lz + 0.22), (0.10, 0.10, 0.18), amber
    )
    crystal.rotation_euler = base.rotation_euler

    _descent_burrow(shelf, inv, down, (ice, frost, basalt), rng)
