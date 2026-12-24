"""Build the Nivalis watch training ground and widening ice fissure behind the Barracks."""

import math
from itertools import pairwise

import bmesh
import bpy
from asset_helpers import box, cone, ico, material
from mathutils import Matrix, Vector

SOLID_PREFIX = 'Training solid '
TRIM_PREFIX = 'Training trim '
LAMP_NAME = f'{TRIM_PREFIX}watch lamp'

SHELF_TILT_X = 0.015
DEFAULT_SHELF_BOUNDS = (-60.0, 60.0, -80.0, 80.0, -0.75, 0.75)

# Widening fissure geometry in Bevy world (X, Z) coordinates; Blender Y = -Bevy Z.
# Depth (2.55 m) exceeds the player's 2.21 m jump apex so missed jumps recover via the
# walkable south return slope (5.1 m run, ~26.6 deg, normal.y ~0.894) rather than
# hopping straight up the vertical walls. Keep walls strictly vertical (zero inward batter)
# so a player pushing forward into a cliff wall on a short jump drops cleanly to the catch floor.
FISSURE_DEPTH = 2.55
FISSURE_WALL_INSET = 0.0
RAMP_TOP_Z = -10.5
RAMP_BOTTOM_Z = -15.6

# Ordered from south (higher Bevy Z / lower Blender Y) to north:
# (Bevy Z, west rim X, east rim X).
# - Narrow crossing (Z = -18.5..-14.5): uniform 3.0 m span (-27.0..-24.0) for walk jumps.
# - Wide crossing (Z = -28.5..-24.5): uniform 10.8 m span (-33.4..-22.6) so ordinary run
#   jumps fall short while forward sprint jumps clear with generous timing margin.
FISSURE_ROWS = (
    (-10.5, -26.8, -24.2),  # South return ramp mouth (flush with Ice shelf, 1.0 m north of bypass)
    (-14.5, -27.0, -24.0),  # South edge of narrow crossing lane
    (-15.6, -27.0, -24.0),  # Bottom of return ramp / start of flat catch floor
    (-18.5, -27.0, -24.0),  # North edge of narrow crossing lane
    (-21.5, -30.6, -23.2),  # Mid widening fault bend
    (-24.5, -33.4, -22.6),  # South edge of wide crossing lane
    (-28.5, -33.4, -22.6),  # North edge of wide crossing lane
    (-30.0, -31.8, -24.2),  # Chamfered north headwall (3.5 m south of north bypass)
)

# Shelf cutout patch bounds in Blender world XY (strictly encloses FISSURE_ROWS with margin).
PATCH_X0 = -36.0
PATCH_X1 = -20.0
PATCH_Y0 = 8.5
PATCH_Y1 = 32.0

# Blender coordinates (Bevy x, -Bevy z, 1.2) for the ten ice escarpments shifted out of
# the training yard behind the Barracks to frame its south, north, and west shoulders
# without disturbing the caravan road, north trail, or Worm Nest screening.
ESCARPMENT_MOVES = {
    # South shoulder (clear of Family, Workshop, caravan road, and the Z=-9.5 south bypass).
    'Ice escarpment.037': (-24.5, -0.5, 1.20),
    'Ice escarpment.045': (-34.5, -1.0, 1.20),
    'Ice escarpment.059': (-42.0, 1.0, 1.20),
    'Ice escarpment.046': (-41.0, -3.5, 1.20),
    # North shoulder (reinforces the Worm Nest south ridge while leaving the Z=-33.5 bypass open).
    'Ice escarpment.027': (-18.5, 43.5, 1.20),
    'Ice escarpment.055': (-24.0, 43.5, 1.20),
    'Ice escarpment.023': (-38.0, 43.5, 1.20),
    # West rim backing (tucked behind the X=-45.5 perimeter cliff for layered skyline relief).
    'Ice escarpment.013': (-51.0, 10.0, 1.20),
    'Ice escarpment.009': (-50.5, 24.0, 1.20),
    'Ice escarpment.011': (-50.8, 38.0, 1.20),
}

# Restrained amber watch lamp pylons in Bevy (X, Z) coordinates plus yaw in radians.
# Positioned on lane flanks (>= 2.6 m off crossing centerlines and >= 1.4 m off bypasses)
# so takeoff lips, target banks, far-bank turn, and the return slope mouth read clearly in polar night.
LAMP_PYLONS = (
    ('approach entry', -4.8, -14.6, 0.45),
    ('narrow takeoff', -23.1, -13.7, 0.0),
    ('narrow landing', -29.2, -19.4, math.pi),
    ('far bank turn', -42.8, -22.0, -math.pi / 2),
    ('wide takeoff', -34.3, -23.6, 0.0),
    ('wide landing', -21.7, -29.4, math.pi),
    ('return slope exit', -27.8, -10.9, -0.35),
    ('return landing', -14.8, -31.1, math.pi),
)

# Worn ceramic guide posts paired opposite each crossing lamp and at the return slope mouth.
# (label, Bevy x, Bevy z, tilt_radians)
CERAMIC_POSTS = (
    ('narrow takeoff north', -22.8, -19.3, 0.06),
    ('narrow landing south', -28.0, -13.7, -0.05),
    ('wide takeoff north', -34.3, -29.4, 0.05),
    ('wide landing south', -21.7, -23.6, -0.06),
    ('return slope east', -23.2, -10.9, 0.04),
)

# Flush ceramic/slate runner slabs in Bevy (X, Z) coordinates and (width_x, length_z).
APPROACH_SLABS = (
    (-7.8, -16.5, 2.0, 2.5),
    (-10.8, -16.5, 2.0, 2.5),
    (-13.8, -16.5, 2.0, 2.5),
    (-16.8, -16.5, 2.0, 2.5),
    (-19.8, -16.5, 2.0, 2.5),
)

FAR_BANK_SLABS = (
    (-39.5, -18.5, 2.3, 2.0),
    (-39.5, -21.5, 2.3, 2.0),
    (-39.5, -24.5, 2.3, 2.0),
)

RETURN_SLABS = (
    (-17.8, -26.5, 2.2, 2.5),
    (-14.6, -24.4, 2.1, 2.3),
    (-11.4, -21.2, 2.1, 2.3),
)

# Four ochre-banded threshold pads framing the carved crossing lips:
# (label, Bevy x, Bevy z, stripe_offset_x, travel_dir_x)
# travel_dir_x is -1 for westbound narrow crossing and +1 for eastbound wide crossing.
THRESHOLD_PADS = (
    ('narrow takeoff', -22.6, -16.5, -0.78, -1),
    ('narrow landing', -28.4, -16.5, 0.78, -1),
    ('wide takeoff', -34.8, -26.5, 0.78, 1),
    ('wide landing', -21.2, -26.5, -0.78, 1),
)

# Low boundary piers framing the outer south and north edges of the drill ground.
SOUTH_BOUNDARY_XS = (-19.0, -26.5, -34.0)
SOUTH_BOUNDARY_Z = -6.3
NORTH_BOUNDARY_XS = (-19.0, -26.5, -34.0)
NORTH_BOUNDARY_Z = -36.8

# Flanking entry bollard on the north side of the Barracks turn (leaves a 5.6 m wide mouth).
NORTH_ENTRY_BOLLARD = (-7.2, -20.2)

# Compact watch gear bench tucked flush against the Barracks rear wall (X=-12.50).
GEAR_BENCH_SITE = (-12.95, -10.15)


def is_training_ground(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_training_ground(obj.name):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)


def reposition_escarpments():
    for name, location in ESCARPMENT_MOVES.items():
        obj = bpy.data.objects.get(name)
        if obj is not None:
            obj.location = location


def _shelf_local_bounds(shelf):
    """Read existing Ice shelf local (min_x, max_x, min_y, max_y, min_z, max_z) extents."""
    verts = shelf.data.vertices
    if not verts:
        return DEFAULT_SHELF_BOUNDS
    xs = [v.co.x for v in verts]
    ys = [v.co.y for v in verts]
    zs = [v.co.z for v in verts]
    return (min(xs), max(xs), min(ys), max(ys), min(zs), max(zs))


def _world_xy_to_shelf_local_xy(shelf, wx, wy, lz):
    """Convert Blender world (wx, wy) on the plane local z=lz into Ice shelf local (lx, ly)."""
    c = math.cos(shelf.rotation_euler.x)
    s = math.sin(shelf.rotation_euler.x)
    lx = wx - shelf.location.x
    ly = (wy - shelf.location.y + lz * s) / c
    return lx, ly


def _shelf_surface_world(shelf, wx, wy, depth=0.0):
    """Return Blender world position at (wx, wy) offset `depth` metres below the shelf top plane."""
    top_lz = _shelf_local_bounds(shelf)[5]
    lx, ly = _world_xy_to_shelf_local_xy(shelf, wx, wy, top_lz)
    return shelf.matrix_world @ Vector((lx, ly, top_lz - depth))


def _shelf_height(shelf, inv, down, x, y):
    hit, loc, _, _ = shelf.ray_cast(inv @ Vector((x, y, 20.0)), down)
    if not hit:
        raise RuntimeError(f'Training ground point ({x:.2f}, {y:.2f}) missed Ice shelf')
    return (shelf.matrix_world @ loc).z


def _ramp_depth_fraction(bz):
    """Return 0.0 at the south ramp mouth (flush with shelf) to 1.0 on the flat catch floor."""
    span = RAMP_TOP_Z - RAMP_BOTTOM_Z
    return max(0.0, min(1.0, (RAMP_TOP_Z - bz) / span))


def _build_plane_with_opening(bm, lz, flip_winding, shelf, bounds):
    """Create a clean, T-junction-free quad sheet at local z=lz with FISSURE_ROWS cut out."""
    min_x, max_x, min_y, max_y, _, top_lz = bounds
    cache = {}

    def vert(lx, ly):
        key = (round(lx, 6), round(ly, 6))
        v = cache.get(key)
        if v is None:
            v = bm.verts.new((lx, ly, lz))
            cache[key] = v
        return v

    def quad(p0, p1, p2, p3):
        verts = (vert(*p0), vert(*p1), vert(*p2), vert(*p3))
        if flip_winding:
            verts = (verts[0], verts[3], verts[2], verts[1])
        bm.faces.new(verts)

    # Convert the patch bounds and fissure rows into Ice shelf local XY on the top plane
    # so top and bottom cuts stay vertically aligned in local space.
    px0, py0 = _world_xy_to_shelf_local_xy(shelf, PATCH_X0, PATCH_Y0, top_lz)
    px1, py1 = _world_xy_to_shelf_local_xy(shelf, PATCH_X1, PATCH_Y1, top_lz)
    rows = []
    for bz, xw, xe in FISSURE_ROWS:
        wy = -bz
        lxw, ly = _world_xy_to_shelf_local_xy(shelf, xw, wy, top_lz)
        lxe, _ = _world_xy_to_shelf_local_xy(shelf, xe, wy, top_lz)
        rows.append((ly, lxw, lxe))

    # Full list of Y coordinates across the patch (outer south -> fissure rows -> outer north)
    # so adjacent west/east outer strips share every boundary vertex with zero T-junctions.
    patch_ys = [py0, *(r[0] for r in rows), py1]

    # Far south and far north outer strips (full width).
    for x0, x1 in (
        (min_x, px0),
        (px0, rows[0][1]),
        (rows[0][1], rows[0][2]),
        (rows[0][2], px1),
        (px1, max_x),
    ):
        quad((x0, min_y), (x1, min_y), (x1, py0), (x0, py0))

    for x0, x1 in (
        (min_x, px0),
        (px0, rows[-1][1]),
        (rows[-1][1], rows[-1][2]),
        (rows[-1][2], px1),
        (px1, max_x),
    ):
        quad((x0, py1), (x1, py1), (x1, max_y), (x0, max_y))

    # Outer west and east strips split at every patch Y row to share vertices cleanly.
    for y_lo, y_hi in pairwise(patch_ys):
        quad((min_x, y_lo), (px0, y_lo), (px0, y_hi), (min_x, y_hi))
        quad((px1, y_lo), (max_x, y_lo), (max_x, y_hi), (px1, y_hi))

    # Patch south apron (between py0 and row 0).
    y0, xw0, xe0 = rows[0]
    quad((px0, py0), (xw0, py0), (xw0, y0), (px0, y0))
    quad((xw0, py0), (xe0, py0), (xe0, y0), (xw0, y0))
    quad((xe0, py0), (px1, py0), (px1, y0), (xe0, y0))

    # Patch west and east banks flanking the fissure opening (leaving xw..xe completely open).
    for (ya, xwa, xea), (yb, xwb, xeb) in pairwise(rows):
        quad((px0, ya), (xwa, ya), (xwb, yb), (px0, yb))
        quad((xea, ya), (px1, ya), (px1, yb), (xeb, yb))

    # Patch north apron (between last row and py1).
    yn, xwn, xen = rows[-1]
    quad((px0, yn), (xwn, yn), (xwn, py1), (px0, py1))
    quad((xwn, yn), (xen, yn), (xen, py1), (xwn, py1))
    quad((xen, yn), (px1, yn), (px1, py1), (xen, py1))

    return px0, px1, rows, patch_ys, vert


def carve_shelf_opening():
    """Rebuild Ice shelf in place with the widening fissure opening removed from top and bottom."""
    shelf = bpy.data.objects['Ice shelf']
    materials = list(shelf.data.materials)
    bounds = _shelf_local_bounds(shelf)
    min_x, max_x, min_y, max_y, bot_lz, top_lz = bounds

    bm = bmesh.new()
    px0, px1, rows, patch_ys, top_vert = _build_plane_with_opening(bm, top_lz, False, shelf, bounds)
    _, _, _, _, bot_vert = _build_plane_with_opening(bm, bot_lz, True, shelf, bounds)

    # Outer perimeter skirts matching the top/bottom boundary subdivisions so the shelf is watertight.
    south_xs = (min_x, px0, rows[0][1], rows[0][2], px1, max_x)
    north_xs = (min_x, px0, rows[-1][1], rows[-1][2], px1, max_x)
    side_ys = (min_y, *patch_ys, max_y)

    for x0, x1 in pairwise(south_xs):
        bm.faces.new(
            (
                bot_vert(x0, min_y),
                bot_vert(x1, min_y),
                top_vert(x1, min_y),
                top_vert(x0, min_y),
            )
        )
    for x0, x1 in pairwise(north_xs):
        bm.faces.new(
            (
                bot_vert(x1, max_y),
                bot_vert(x0, max_y),
                top_vert(x0, max_y),
                top_vert(x1, max_y),
            )
        )
    for y0, y1 in pairwise(side_ys):
        bm.faces.new(
            (
                bot_vert(min_x, y1),
                bot_vert(min_x, y0),
                top_vert(min_x, y0),
                top_vert(min_x, y1),
            )
        )
        bm.faces.new(
            (
                bot_vert(max_x, y0),
                bot_vert(max_x, y1),
                top_vert(max_x, y1),
                top_vert(max_x, y0),
            )
        )

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(shelf.data)
    bm.free()

    shelf.data.materials.clear()
    for mat in materials:
        shelf.data.materials.append(mat)

    # The new faces need UVs for the collision scene.
    # In the visual scene, firmament.outpost_ice lays its own over these.
    uv = shelf.data.uv_layers.active or shelf.data.uv_layers.new()
    for loop in shelf.data.loops:
        uv.data[loop.index].uv = shelf.data.vertices[loop.vertex_index].co.xy / 17
    shelf.data.update()
    bpy.context.view_layer.update()


def _new_mesh_obj(name, verts, faces, materials, face_materials=None):
    mesh_data = bpy.data.meshes.new(name)
    mesh_data.from_pydata(verts, [], faces)
    for mat in materials:
        mesh_data.materials.append(mat)
    if face_materials is not None:
        for face, mat_idx in zip(mesh_data.polygons, face_materials):
            face.material_index = mat_idx
    bm = bmesh.new()
    bm.from_mesh(mesh_data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_data)
    bm.free()
    mesh_data.update()
    obj = bpy.data.objects.new(name, mesh_data)
    bpy.context.collection.objects.link(obj)
    return obj


def _fissure_cavity(shelf, pal):
    """Build watertight steep walls, flat shallow catch floor, and walkable south return slope."""
    # Precompute top rim, mid-strata ring, and floor vertices in Blender world space.
    top_w, top_e = [], []
    mid_w, mid_e = [], []
    bot_w, bot_e = [], []
    for idx, (bz, xw, xe) in enumerate(FISSURE_ROWS):
        wy = -bz
        frac = _ramp_depth_fraction(bz)
        depth = FISSURE_DEPTH * frac
        inset = FISSURE_WALL_INSET * frac
        # Also batter the north headwall slightly southward at full depth.
        wy_mid = wy - 0.45 * FISSURE_WALL_INSET if idx == len(FISSURE_ROWS) - 1 else wy
        wy_bot = wy - FISSURE_WALL_INSET if idx == len(FISSURE_ROWS) - 1 else wy

        top_w.append(_shelf_surface_world(shelf, xw, wy, 0.0))
        top_e.append(_shelf_surface_world(shelf, xe, wy, 0.0))
        mid_w.append(_shelf_surface_world(shelf, xw + 0.45 * inset, wy_mid, 0.45 * depth))
        mid_e.append(_shelf_surface_world(shelf, xe - 0.45 * inset, wy_mid, 0.45 * depth))
        bot_w.append(_shelf_surface_world(shelf, xw + inset, wy_bot, depth))
        bot_e.append(_shelf_surface_world(shelf, xe - inset, wy_bot, depth))

    # 1. Walkable south return slope (rows 0 -> 2, Z = -10.5..-15.6) as a solid 0.45 m thick slab.
    ramp_verts = []
    ramp_faces = []
    ramp_thickness = Vector((0.0, 0.0, -0.45))
    for i in range(3):
        ramp_verts.extend(
            [bot_w[i], bot_e[i], bot_w[i] + ramp_thickness, bot_e[i] + ramp_thickness]
        )
    for i in range(2):
        a = i * 4
        b = (i + 1) * 4
        ramp_faces.extend(
            [
                (a, a + 1, b + 1, b),  # walkable top
                (a + 2, b + 2, b + 3, a + 3),  # underside
                (a, b, b + 2, a + 2),  # west thickness cheek
                (a + 1, a + 3, b + 3, b + 1),  # east thickness cheek
            ]
        )
    ramp_faces.extend([(0, 2, 3, 1), (8, 9, 11, 10)])
    _new_mesh_obj(
        f'{SOLID_PREFIX}fissure ramp',
        ramp_verts,
        ramp_faces,
        (pal['polished_ice'],),
    )

    # 2. Flat shallow catch floor (rows 2 -> 7, Z = -15.6..-30.0) as a solid 0.45 m thick slab.
    floor_verts = []
    floor_faces = []
    floor_thickness = Vector((0.0, 0.0, -0.45))
    for i in range(2, len(FISSURE_ROWS)):
        floor_verts.extend(
            [bot_w[i], bot_e[i], bot_w[i] + floor_thickness, bot_e[i] + floor_thickness]
        )
    count = len(FISSURE_ROWS) - 2
    for i in range(count - 1):
        a = i * 4
        b = (i + 1) * 4
        floor_faces.extend(
            [
                (a, a + 1, b + 1, b),  # walkable catch floor
                (a + 2, b + 2, b + 3, a + 3),  # underside
                (a, b, b + 2, a + 2),  # west edge
                (a + 1, a + 3, b + 3, b + 1),  # east edge
            ]
        )
    last = (count - 1) * 4
    floor_faces.extend([(0, 2, 3, 1), (last, last + 1, last + 3, last + 2)])
    _new_mesh_obj(
        f'{SOLID_PREFIX}fissure floor',
        floor_verts,
        floor_faces,
        (pal['basalt'],),
    )

    # 3. Steep two-strata fissure walls (upper cleaved ice, lower dark basalt bedrock).
    # Keep wall faces flush with the shelf opening rim so there is no lip snag.
    wall_verts = []
    wall_faces = []
    wall_mats = []

    def add_wall_strip(p_top_a, p_top_b, p_mid_a, p_mid_b, p_bot_a, p_bot_b, out_dir, upper_mat):
        base = len(wall_verts)
        back = out_dir * 0.45
        # Tuck the outer backing top edge below the shelf plane so no wall face is coplanar
        # with the surrounding Ice shelf top surface (avoiding z-fighting and duplicate rim collision).
        top_back_a = p_top_a + back - Vector((0.0, 0.0, 0.08))
        top_back_b = p_top_b + back - Vector((0.0, 0.0, 0.08))
        bot_back_a = Vector(
            (p_bot_a.x + back.x, p_bot_a.y + back.y, min(p_bot_a.z, top_back_a.z - 0.10))
        )
        bot_back_b = Vector(
            (p_bot_b.x + back.x, p_bot_b.y + back.y, min(p_bot_b.z, top_back_b.z - 0.10))
        )
        wall_verts.extend(
            [
                p_top_a,
                p_top_b,
                p_mid_a,
                p_mid_b,
                p_bot_a,
                p_bot_b,
                top_back_a,
                top_back_b,
                bot_back_a,
                bot_back_b,
            ]
        )
        # Inner upper ice face, inner lower basalt face, plus solid rear/top/bottom shell.
        quads = [
            ((base + 0, base + 2, base + 3, base + 1), upper_mat),
            ((base + 2, base + 4, base + 5, base + 3), 1),
            ((base + 6, base + 7, base + 9, base + 8), 1),
            ((base + 0, base + 1, base + 7, base + 6), 0),
            ((base + 4, base + 8, base + 9, base + 5), 1),
            ((base + 0, base + 6, base + 8, base + 4), 1),
            ((base + 1, base + 5, base + 9, base + 7), 1),
        ]
        for face, mat_idx in quads:
            # Skip degenerate zero-height faces at the south ramp mouth (row 0 has depth 0).
            v0, v1, v2, v3 = (wall_verts[idx] for idx in face)
            if (v1 - v0).cross(v2 - v0).length > 1e-4 or (v2 - v0).cross(v3 - v0).length > 1e-4:
                wall_faces.append(face)
                wall_mats.append(mat_idx)

    for i in range(len(FISSURE_ROWS) - 1):
        # West wall (backs outward to -X).
        w_dir = (top_w[i + 1] - top_w[i]).normalized()
        w_out = Vector((-w_dir.y, w_dir.x, 0.0)).normalized()
        if w_out.x > 0:
            w_out = -w_out
        upper_mat = 2 if i in (1, 3, 5) else 0
        add_wall_strip(
            top_w[i],
            top_w[i + 1],
            mid_w[i],
            mid_w[i + 1],
            bot_w[i],
            bot_w[i + 1],
            w_out,
            upper_mat,
        )
        # East wall (backs outward to +X).
        e_dir = (top_e[i + 1] - top_e[i]).normalized()
        e_out = Vector((e_dir.y, -e_dir.x, 0.0)).normalized()
        if e_out.x < 0:
            e_out = -e_out
        upper_mat = 2 if i in (2, 4) else 0
        add_wall_strip(
            top_e[i + 1],
            top_e[i],
            mid_e[i + 1],
            mid_e[i],
            bot_e[i + 1],
            bot_e[i],
            e_out,
            upper_mat,
        )

    # North headwall closing the wide end (backs outward to +Y / north).
    add_wall_strip(
        top_w[-1],
        top_e[-1],
        mid_w[-1],
        mid_e[-1],
        bot_w[-1],
        bot_e[-1],
        Vector((0.0, 1.0, 0.0)),
        0,
    )

    _new_mesh_obj(
        f'{SOLID_PREFIX}fissure walls',
        wall_verts,
        wall_faces,
        (pal['ice'], pal['basalt'], pal['frost']),
        wall_mats,
    )


def _fractured_ice_trim(shelf, pal):
    """Add non-solid fractured ice plates, frost rim seams, and subsurface ledges for depth cues."""
    # 1. Flush pale frost seams along both crossing lips and widening rims (kept at/below shelf height
    #    and non-solid so player movement never snags on decorative lips).
    rim_specs = [
        # Narrow crossing east & west fractured lips
        (-23.86, -16.5, 0.24, 3.6, 0.0, pal['frost']),
        (-27.14, -16.5, 0.24, 3.6, 0.0, pal['frost']),
        # Wide crossing west & east fractured lips
        (-33.56, -26.5, 0.28, 3.8, 0.0, pal['frost']),
        (-22.44, -26.5, 0.28, 3.8, 0.0, pal['frost']),
    ]
    for idx, (bx, bz, wx, lz, yaw, mat) in enumerate(rim_specs, start=1):
        pos = _shelf_surface_world(shelf, bx, -bz, 0.012)
        tilt = (Matrix.Rotation(SHELF_TILT_X, 3, 'X') @ Matrix.Rotation(yaw, 3, 'Z')).to_euler(
            'XYZ'
        )
        slab = box(f'{TRIM_PREFIX}fractured lip {idx}', pos, (wx, lz, 0.036), mat)
        slab.rotation_euler = tilt

    # 2. Subsurface fractured ice shelves embedded cleanly along the upper walls (below shelf
    #    level, non-solid) and aligned to each wall's yaw (local +Y = (-sin yaw, cos yaw)).
    sub_ledges = [
        (-27.0, -16.5, 0.30, 2.8, 0.52, 0.0),
        (-24.0, -16.5, 0.30, 2.6, 0.62, 0.0),
        (-28.8, -20.0, 0.34, 2.6, 0.55, math.atan2(3.6, 3.0)),
        (-32.0, -23.0, 0.34, 2.5, 0.65, math.atan2(2.8, 3.0)),
        (-23.6, -20.0, 0.32, 2.6, 0.58, math.atan2(-0.8, 3.0)),
        (-22.9, -23.0, 0.32, 2.6, 0.54, math.atan2(-0.6, 3.0)),
        (-33.4, -26.5, 0.32, 3.2, 0.55, 0.0),
        (-22.6, -26.5, 0.32, 3.2, 0.60, 0.0),
        (-28.0, -29.95, 5.4, 0.38, 0.58, 0.0),
    ]
    for idx, (bx, bz, wx, ly, depth, wall_yaw) in enumerate(sub_ledges, start=1):
        pos = _shelf_surface_world(shelf, bx, -bz, depth)
        ledge = box(
            f'{TRIM_PREFIX}fracture shelf {idx}',
            pos,
            (wx, ly, 0.16),
            pal['frost'] if idx % 2 else pal['ice'],
        )
        ledge.rotation_euler = (
            Matrix.Rotation(SHELF_TILT_X, 3, 'X') @ Matrix.Rotation(wall_yaw, 3, 'Z')
        ).to_euler('XYZ')

    # 3. Low faceted fractured ice plates & cleaved wedges along the non-crossing mid walls
    #    and north headwall (strictly outside crossing lanes Z=-18.5..-14.5 and Z=-28.5..-24.5).
    shoulder_plates = [
        (-28.8, -20.0, (0.58, 1.35, 0.24), math.atan2(3.6, 3.0), 0.18),
        (-30.9, -21.7, (0.64, 1.55, 0.30), math.atan2(3.2, 3.0), 0.22),
        (-32.5, -23.4, (0.56, 1.25, 0.22), math.atan2(2.8, 3.0), 0.16),
        (-23.0, -20.2, (0.52, 1.25, 0.22), math.atan2(-0.8, 3.0), -0.16),
        (-22.6, -22.8, (0.54, 1.30, 0.24), math.atan2(-0.6, 3.0), -0.18),
        (-25.4, -30.25, (1.65, 0.62, 0.28), 0.12, 0.16),
        (-28.0, -30.35, (2.10, 0.72, 0.34), -0.05, 0.20),
        (-30.6, -30.25, (1.55, 0.60, 0.26), -0.14, 0.15),
    ]
    for idx, (bx, bz, dims, yaw, roll) in enumerate(shoulder_plates, start=1):
        pos = _shelf_surface_world(shelf, bx, -bz, -dims[2] * 0.22)
        plate = ico(
            f'{TRIM_PREFIX}fractured ice slab {idx}',
            pos,
            (dims[0] * 0.5, dims[1] * 0.5, dims[2] * 0.55),
            pal['frost'] if idx % 2 else pal['ice'],
            1,
        )
        plate.rotation_euler = (
            Matrix.Rotation(SHELF_TILT_X, 3, 'X')
            @ Matrix.Rotation(yaw, 3, 'Z')
            @ Matrix.Rotation(roll, 3, 'Y')
        ).to_euler('XYZ')

    # 4. Recessed non-solid tread markers running up the walkable return slope so players
    #    standing on the catch floor immediately see the safe way out.
    slope_angle = math.atan2(FISSURE_DEPTH, RAMP_TOP_Z - RAMP_BOTTOM_Z)
    for idx, bz in enumerate((-15.0, -14.0, -13.0, -12.0, -11.1), start=1):
        frac = _ramp_depth_fraction(bz)
        pos = _shelf_surface_world(shelf, -25.5, -bz, FISSURE_DEPTH * frac - 0.012)
        bar = box(
            f'{TRIM_PREFIX}return slope tread {idx}',
            pos,
            (1.75, 0.24, 0.030),
            pal['ochre'] if idx in (1, 3, 5) else pal['lining'],
        )
        bar.rotation_euler = (SHELF_TILT_X - slope_angle, 0.0, 0.0)


def _palette():
    return {
        'shell': bpy.data.materials['Ceramic shell'],
        'basalt': bpy.data.materials['Basalt'],
        'amber': bpy.data.materials['Amber habitation'],
        'ice': bpy.data.materials['Blue graphite ice'],
        'polished_ice': bpy.data.materials.get('Wind polished ice')
        or material('Wind polished ice', (0.13, 0.22, 0.28), metal=0.4, roughness=0.35),
        'frost': bpy.data.materials.get('Rim frost seams')
        or material('Rim frost seams', (0.115, 0.185, 0.237), metal=0.2, roughness=0.78),
        'deck': bpy.data.materials.get('Village deck')
        or material('Village deck', (0.074, 0.086, 0.093), metal=0.16),
        'frame': bpy.data.materials.get('Village frame')
        or material('Village frame', (0.054, 0.067, 0.082), metal=0.56),
        'lining': bpy.data.materials.get('Village lining')
        or material('Village lining', (0.125, 0.153, 0.17), metal=0.28),
        'ochre': bpy.data.materials.get('Village ochre')
        or material('Village ochre', (0.33, 0.245, 0.111), metal=0.10),
    }


def _lamp_pylon(label, bx, bz, yaw, shelf, inv, down, pal):
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    # Single solid tapered ceramic shaft embedded cleanly below the sloped ice.
    shaft = cone(
        f'{SOLID_PREFIX}{label} pylon',
        (cx, cy, gz + 0.78),
        0.24,
        1.86,
        pal['shell'],
        0.16,
    )
    shaft.rotation_euler.z = yaw
    # Grounding basalt collar, watch ochre band, and alloy lantern cage as visual trim.
    plinth = cone(
        f'{TRIM_PREFIX}{label} plinth',
        (cx, cy, gz + 0.09),
        0.34,
        0.34,
        pal['basalt'],
        0.25,
    )
    plinth.rotation_euler.z = yaw
    band = cone(
        f'{TRIM_PREFIX}{label} band',
        (cx, cy, gz + 1.18),
        0.215,
        0.14,
        pal['ochre'],
        0.205,
    )
    band.rotation_euler.z = yaw
    cap_base = cone(
        f'{TRIM_PREFIX}{label} lamp tray',
        (cx, cy, gz + 1.72),
        0.21,
        0.08,
        pal['frame'],
        0.23,
    )
    cap_base.rotation_euler.z = yaw
    # Glowing amber fixture crystal uses LAMP_NAME so Bevy binds a restrained amber PointLight.
    lamp = ico(LAMP_NAME, (cx, cy, gz + 1.88), (0.105, 0.105, 0.16), pal['amber'], 1)
    lamp.rotation_euler.z = yaw
    hood = cone(
        f'{TRIM_PREFIX}{label} lamp hood',
        (cx, cy, gz + 2.09),
        0.25,
        0.11,
        pal['frame'],
        0.14,
    )
    hood.rotation_euler.z = yaw
    for side in (-1, 1):
        ox = math.cos(yaw) * side * 0.165
        oy = math.sin(yaw) * side * 0.165
        strut = box(
            f'{TRIM_PREFIX}{label} cage strut {side}',
            (cx + ox, cy + oy, gz + 1.90),
            (0.045, 0.055, 0.34),
            pal['frame'],
        )
        strut.rotation_euler.z = yaw


def _ceramic_post(label, bx, bz, tilt_y, shelf, inv, down, pal):
    """Build a worn ceramic watch guide post pairing opposite a crossing lamp."""
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    post = cone(
        f'{SOLID_PREFIX}{label} post',
        (cx, cy, gz + 0.48),
        0.24,
        1.14,
        pal['shell'],
        0.17,
    )
    post.rotation_euler.y = tilt_y
    cone(
        f'{TRIM_PREFIX}{label} post plinth',
        (cx, cy, gz + 0.08),
        0.31,
        0.28,
        pal['basalt'],
        0.24,
    )
    band = cone(
        f'{TRIM_PREFIX}{label} post band',
        (cx + tilt_y * 0.32, cy, gz + 0.78),
        0.205,
        0.12,
        pal['ochre'],
        0.195,
    )
    band.rotation_euler.y = tilt_y
    cap = cone(
        f'{TRIM_PREFIX}{label} post cap',
        (cx + tilt_y * 0.56, cy, gz + 1.07),
        0.19,
        0.09,
        pal['frame'],
        0.13,
    )
    cap.rotation_euler = (0.04, tilt_y * 1.4, 0.0)


def _flush_slab(
    name, bx, bz, wx, lz, shelf, inv, down, pal, yaw=0.0, stripe_offset_x=None, chevron_dir=None
):
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    tilt = (Matrix.Rotation(SHELF_TILT_X, 3, 'X') @ Matrix.Rotation(yaw, 3, 'Z')).to_euler('XYZ')
    # Thin visual deck plate aligned to the shelf slope so movement stays snag-free.
    plate = box(f'{TRIM_PREFIX}{name}', (cx, cy, gz - 0.008), (wx, lz, 0.052), pal['deck'])
    plate.rotation_euler = tilt
    border = box(
        f'{TRIM_PREFIX}{name} rim',
        (cx, cy, gz - 0.014),
        (wx + 0.14, lz + 0.14, 0.046),
        pal['frame'],
    )
    border.rotation_euler = tilt
    if stripe_offset_x is not None:
        sx = cx + stripe_offset_x
        sz = _shelf_height(shelf, inv, down, sx, cy)
        stripe = box(
            f'{TRIM_PREFIX}{name} stripe',
            (sx, cy, sz + 0.004),
            (0.24, lz - 0.36, 0.042),
            pal['ochre'],
        )
        stripe.rotation_euler = tilt
    if chevron_dir is not None:
        # Flush directional chevron pointing in travel_dir_x (-1 west, +1 east).
        tip_x = cx + chevron_dir * 0.24
        for side in (-1, 1):
            arm_x = tip_x - chevron_dir * 0.28
            arm_y = cy + side * 0.24
            arm_z = _shelf_height(shelf, inv, down, arm_x, arm_y)
            arm = box(
                f'{TRIM_PREFIX}{name} chevron {side}',
                (arm_x, arm_y, arm_z + 0.004),
                (0.70, 0.15, 0.036),
                pal['ochre'],
            )
            angle = -side * chevron_dir * 0.65
            arm.rotation_euler = (
                Matrix.Rotation(SHELF_TILT_X, 3, 'X') @ Matrix.Rotation(angle, 3, 'Z')
            ).to_euler('XYZ')


def _boundary_run(label, xs, bz, shelf, inv, down, pal):
    anchors = []
    for idx, bx in enumerate(xs, start=1):
        cx, cy = bx, -bz
        gz = _shelf_height(shelf, inv, down, cx, cy)
        cone(
            f'{SOLID_PREFIX}{label} pier {idx}',
            (cx, cy, gz + 0.38),
            0.28,
            0.96,
            pal['basalt'],
            0.21,
        )
        cone(
            f'{TRIM_PREFIX}{label} pier cap {idx}',
            (cx, cy, gz + 0.88),
            0.23,
            0.12,
            pal['shell'],
            0.18,
        )
        cone(
            f'{TRIM_PREFIX}{label} pier band {idx}',
            (cx, cy, gz + 0.62),
            0.255,
            0.09,
            pal['ochre'],
            0.245,
        )
        anchors.append(Vector((cx, cy, gz + 0.64)))

    for idx in range(len(anchors) - 1):
        start, end = anchors[idx], anchors[idx + 1]
        span = end - start
        rail = box(
            f'{TRIM_PREFIX}{label} rail {idx + 1}',
            (start + end) / 2,
            (span.length - 0.36, 0.09, 0.08),
            pal['frame'],
        )
        rail.rotation_euler.z = math.atan2(span.y, span.x)


def _entry_bollard(shelf, inv, down, pal):
    bx, bz = NORTH_ENTRY_BOLLARD
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    cone(f'{SOLID_PREFIX}entry north bollard', (cx, cy, gz + 0.50), 0.27, 1.24, pal['shell'], 0.19)
    cone(
        f'{TRIM_PREFIX}entry north bollard base',
        (cx, cy, gz + 0.08),
        0.34,
        0.30,
        pal['basalt'],
        0.27,
    )
    cone(
        f'{TRIM_PREFIX}entry north bollard band',
        (cx, cy, gz + 0.82),
        0.23,
        0.12,
        pal['ochre'],
        0.22,
    )
    cone(
        f'{TRIM_PREFIX}entry north bollard cap', (cx, cy, gz + 1.15), 0.21, 0.09, pal['frame'], 0.15
    )


def _barracks_gear_bench(shelf, inv, down, pal):
    """Anchor the yard to the Barracks rear wall with a compact watch kit bench."""
    bx, bz = GEAR_BENCH_SITE
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    box(f'{SOLID_PREFIX}gear bench', (cx, cy, gz + 0.34), (0.82, 2.70, 0.78), pal['lining'])
    box(f'{TRIM_PREFIX}gear bench deck', (cx, cy, gz + 0.75), (0.90, 2.82, 0.09), pal['frame'])
    box(
        f'{TRIM_PREFIX}gear bench stripe',
        (cx - 0.43, cy, gz + 0.60),
        (0.04, 2.46, 0.10),
        pal['ochre'],
    )
    # Spare ceramic drill kit case and practice stave frame resting on the bench.
    box(
        f'{TRIM_PREFIX}gear kit case',
        (cx - 0.04, cy + 0.72, gz + 0.96),
        (0.54, 0.76, 0.32),
        pal['shell'],
    )
    box(
        f'{TRIM_PREFIX}gear kit clasp',
        (cx - 0.32, cy + 0.72, gz + 0.96),
        (0.05, 0.16, 0.14),
        pal['ochre'],
    )
    for idx, dy in enumerate((-0.82, -0.44, -0.06), start=1):
        stave = cone(
            f'{TRIM_PREFIX}spare marker stave {idx}',
            (cx + 0.24, cy + dy, gz + 1.32),
            0.055,
            1.15,
            pal['frame'],
            0.045,
        )
        stave.rotation_euler.y = 0.16


def build():
    clear()
    carve_shelf_opening()
    bpy.context.view_layer.update()
    shelf = bpy.data.objects['Ice shelf']
    inv = shelf.matrix_world.inverted()
    down = inv.to_3x3() @ Vector((0, 0, -1))
    pal = _palette()

    _fissure_cavity(shelf, pal)
    _fractured_ice_trim(shelf, pal)

    for label, bx, bz, yaw in LAMP_PYLONS:
        _lamp_pylon(label, bx, bz, yaw, shelf, inv, down, pal)

    for label, bx, bz, tilt_y in CERAMIC_POSTS:
        _ceramic_post(label, bx, bz, tilt_y, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(APPROACH_SLABS, start=1):
        _flush_slab(f'approach slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(FAR_BANK_SLABS, start=1):
        _flush_slab(f'far bank slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(RETURN_SLABS, start=1):
        yaw = 0.0 if idx == 1 else -0.62
        _flush_slab(f'return slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal, yaw=yaw)

    for label, bx, bz, stripe_offset_x, chevron_dir in THRESHOLD_PADS:
        _flush_slab(
            f'{label} threshold',
            bx,
            bz,
            2.1,
            3.6,
            shelf,
            inv,
            down,
            pal,
            stripe_offset_x=stripe_offset_x,
            chevron_dir=chevron_dir,
        )

    _boundary_run('south boundary', SOUTH_BOUNDARY_XS, SOUTH_BOUNDARY_Z, shelf, inv, down, pal)
    _boundary_run('north boundary', NORTH_BOUNDARY_XS, NORTH_BOUNDARY_Z, shelf, inv, down, pal)
    _entry_bollard(shelf, inv, down, pal)
    _barracks_gear_bench(shelf, inv, down, pal)
