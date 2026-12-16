"""Build the alien crossing inn cellar visual and collision geometry.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y), matching
worm_nest_interior.py. The cellar progresses north (-Z) from the upper hatch
landing (y = 0.0) down a smooth ramp to the main vault floor (y = -1.2):

  1. Hatch landing & ordered storage vestibule (z = +3.5..-2.0, y = 0.0)
     with nested fired-basalt ceramic vessels in heated alloy cradles.
  2. Walkable descent ramp (z = -2.0..-6.5, y = 0.0 -> -1.2).
  3. Split-seal corridor & straight charge lane (z = -6.5..-17.5, y = -1.2).
  4. Cold storage fin gallery (z = -17.5..-26.5, y = -1.2) with solid
     staggered cooling fins that block spit while leaving weaving lanes.
  5. Overgrown infestation vault (z = -26.5..-36.5, y = -1.2) with mid-room
     cover, lateral space, translucent egg clusters, shed plates, and burrows
     overtaking the north architecture.
"""

import math
import random

import bmesh
import bpy
from asset_helpers import box, cone, ico, material

SOLID_PREFIX = 'Inn cellar solid '
TRIM_PREFIX = 'Inn cellar trim '

UPPER_FLOOR_Y = 0.0
LOWER_FLOOR_Y = -1.2
FLOOR_THICKNESS = 0.6
WALL_THICKNESS = 0.9
CEILING_THICKNESS = 0.7
OVERLAP = 0.25


def _solid_box(name, x0, x1, y0, y1, z0, z1, mat, solids):
    """Spawn a solid closed box in Bevy-local bounds and record it for collision."""
    cx = (x0 + x1) * 0.5
    cy = (y0 + y1) * 0.5
    cz = (z0 + z1) * 0.5
    obj = box(f'{SOLID_PREFIX}{name}', (cx, -cz, cy), (x1 - x0, z1 - z0, y1 - y0), mat)
    solids.add(obj.name)
    return obj


def _trim_box(name, x0, x1, y0, y1, z0, z1, mat):
    """Spawn a visual-only box in Bevy-local bounds."""
    cx = (x0 + x1) * 0.5
    cy = (y0 + y1) * 0.5
    cz = (z0 + z1) * 0.5
    return box(f'{TRIM_PREFIX}{name}', (cx, -cz, cy), (x1 - x0, z1 - z0, y1 - y0), mat)


def _wall_x(name, x_inner, outward_sign, y_bot, y_top, z0, z1, mat, solids):
    """Build a solid Z-running wall whose inner playable face sits at x_inner."""
    if outward_sign < 0:
        x0, x1 = x_inner - WALL_THICKNESS, x_inner
    else:
        x0, x1 = x_inner, x_inner + WALL_THICKNESS
    return _solid_box(name, x0, x1, y_bot, y_top, z0, z1, mat, solids)


def _wall_z(name, z_inner, outward_sign, y_bot, y_top, x0, x1, mat, solids):
    """Build a solid X-running wall whose inner playable face sits at z_inner."""
    if outward_sign < 0:
        z0, z1 = z_inner - WALL_THICKNESS, z_inner
    else:
        z0, z1 = z_inner, z_inner + WALL_THICKNESS
    return _solid_box(name, x0, x1, y_bot, y_top, z0, z1, mat, solids)


def _build_ramp_slab(name, x0, x1, z_top, y_top, z_bot, y_bot, mat, solids):
    """Build a watertight sloped solid ramp meeting upper and lower floors without coplanar overlap."""
    profile = [
        (z_top, y_top),
        (z_bot, y_bot),
    ]
    base_y = y_bot - FLOOR_THICKNESS
    verts = []
    for z, y in profile:
        verts.append((x0, -z, y))
    for z, y in profile:
        verts.append((x1, -z, y))
    for z, _ in profile:
        verts.append((x0, -z, base_y))
    for z, _ in profile:
        verts.append((x1, -z, base_y))

    n = len(profile)
    faces = []
    for i in range(n - 1):
        faces.append((i, i + 1, n + i + 1, n + i))
        faces.append((2 * n + i, 3 * n + i, 3 * n + i + 1, 2 * n + i + 1))
        faces.append((i, 2 * n + i, 2 * n + i + 1, i + 1))
        faces.append((n + i, n + i + 1, 3 * n + i + 1, 3 * n + i))
    faces.append((0, n, 3 * n, 2 * n))
    faces.append((n - 1, 2 * n + n - 1, 3 * n + n - 1, 2 * n - 1))

    full_name = f'{SOLID_PREFIX}{name}'
    mesh = bpy.data.meshes.new(full_name)
    mesh.from_pydata(verts, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(full_name, mesh)
    bpy.context.collection.objects.link(obj)
    solids.add(obj.name)
    return obj


def _lamp(x, y, z, width, depth, mat):
    """Place an amber ceiling lamp matching Bevy's 'Inn hall lamp' fixture_light hook."""
    return box('Inn hall lamp', (x, -z, y), (width, depth, 0.22), mat)


def _nested_vessel_cradle(
    idx, x, floor_y, z, facing_x, mats, solids, breached=False, pop_offset=None
):
    """Place a heated alloy cradle holding nested fired-basalt ceramic vessels."""
    ceramic, glaze, bronze, amber, hollow = mats
    # Solid cradle plinth & vessel body stay tucked against side walls.
    _solid_box(
        f'Vessel cradle {idx}',
        x - 0.68,
        x + 0.68,
        floor_y,
        floor_y + 0.34,
        z - 0.68,
        z + 0.68,
        bronze,
        solids,
    )
    # Warm heated-cradle thermal coil strip along the inward-facing cradle recess.
    if not breached:
        coil_x = x + facing_x * 0.69
        _trim_box(
            f'Cradle coil {idx}',
            coil_x - 0.03,
            coil_x + 0.03,
            floor_y + 0.12,
            floor_y + 0.24,
            z - 0.44,
            z + 0.44,
            amber,
        )

    outer_h = 1.08 if breached else 1.24
    outer = cone(
        f'{SOLID_PREFIX}Ceramic vessel {idx}',
        (x, -z, floor_y + 0.34 + outer_h * 0.5),
        0.54,
        outer_h,
        ceramic,
        top=0.46,
    )
    solids.add(outer.name)

    # Ribbed ceramic bands.
    for band_idx, band_y in enumerate((0.58, 0.96), start=1):
        radius = 0.57 - band_idx * 0.02
        cone(
            f'{TRIM_PREFIX}Vessel rib {idx}-{band_idx}',
            (x, -z, floor_y + band_y),
            radius,
            0.08,
            glaze if band_idx == 2 else bronze,
            top=radius,
        )

    if not breached:
        # Nested inner canister seated inside the outer vessel mouth.
        cone(
            f'{TRIM_PREFIX}Nested canister {idx}',
            (x, -z, floor_y + 1.66),
            0.34,
            0.40,
            glaze,
            top=0.28,
        )
        cone(
            f'{TRIM_PREFIX}Nested cap {idx}',
            (x, -z, floor_y + 1.90),
            0.30,
            0.10,
            bronze,
            top=0.22,
        )
        _trim_box(
            f'Vessel clamp {idx}',
            x - 0.38,
            x + 0.38,
            floor_y + 1.92,
            floor_y + 2.00,
            z - 0.07,
            z + 0.07,
            bronze,
        )
        return

    # Breached vessel: dark open hollow, jagged ceramic rim shards, and popped seal nearby.
    cone(
        f'{TRIM_PREFIX}Breach hollow {idx}',
        (x, -z, floor_y + 1.40),
        0.40,
        0.10,
        hollow,
        top=0.40,
    )
    for side in (-1, 1):
        shard = box(
            f'{TRIM_PREFIX}Rim shard {idx}-{side}',
            (x - facing_x * 0.14, -(z + side * 0.34), floor_y + 1.48),
            (0.18, 0.22, 0.20),
            ceramic,
        )
        shard.rotation_euler.x = side * 0.24
        shard.rotation_euler.y = -facing_x * 0.20
    if pop_offset is not None:
        ox, oz, tilt = pop_offset
        cap = cone(
            f'{TRIM_PREFIX}Split seal cap {idx}',
            (x + ox, -(z + oz), floor_y + 0.055),
            0.34,
            0.09,
            glaze,
            top=0.28,
        )
        cap.rotation_euler = (0.12, tilt * 0.30, tilt)
        strap = box(
            f'{TRIM_PREFIX}Split strap {idx}',
            (x + ox * 0.85, -(z + oz + 0.22), floor_y + 0.025),
            (0.38, 0.09, 0.045),
            bronze,
        )
        strap.rotation_euler.z = tilt * 0.8


def _build_hatch_vestibule_and_ramp(mats, solids):
    """Zone 1 & 2: Upper hatch landing, ordered heated cradles, and walkable descent ramp."""
    basalt, slate, bronze, ceramic, glaze, _frost, amber, _cold, hollow, _, _ = mats
    pod_mats = (ceramic, glaze, bronze, amber, hollow)

    # Upper vestibule floor (y = 0.0, z = -2.0..+3.5, x = -5.5..+5.5) and ceiling (y = 3.8).
    _solid_box(
        'Vestibule floor',
        -5.5 - OVERLAP,
        5.5 + OVERLAP,
        UPPER_FLOOR_Y - FLOOR_THICKNESS,
        UPPER_FLOOR_Y,
        -2.0,
        3.5 + OVERLAP,
        slate,
        solids,
    )
    _solid_box(
        'Vestibule ceiling',
        -5.5 - WALL_THICKNESS,
        5.5 + WALL_THICKNESS,
        3.8,
        3.8 + CEILING_THICKNESS,
        -6.5 - WALL_THICKNESS,
        3.5 + WALL_THICKNESS,
        basalt,
        solids,
    )
    _wall_z(
        'Vestibule south wall',
        3.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -6.0,
        6.0,
        basalt,
        solids,
    )
    _wall_x(
        'Vestibule west wall',
        -5.5,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -6.75,
        3.75,
        basalt,
        solids,
    )
    _wall_x(
        'Vestibule east wall',
        5.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -6.75,
        3.75,
        basalt,
        solids,
    )
    # North shoulders narrowing from 11.0 m vestibule to 9.2 m charge-lane corridor at z = -6.5.
    _wall_z(
        'Vestibule north-west shoulder',
        -6.5,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -6.0,
        -4.6,
        basalt,
        solids,
    )
    _wall_z(
        'Vestibule north-east shoulder',
        -6.5,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        4.6,
        6.0,
        basalt,
        solids,
    )

    # Walkable descent ramp: 6.0 m wide (x = -3.0..+3.0), z = -2.0..-6.5, y = 0.0 -> -1.2.
    _build_ramp_slab(
        'Descent ramp', -3.0, 3.0, -2.0, UPPER_FLOOR_Y, -6.5, LOWER_FLOOR_Y, slate, solids
    )

    # Solid stepped side shelves flanking the ramp (x = -5.5..-3.0 and +3.0..+5.5) holding ordered vessels.
    for side, label in ((-1, 'west'), (1, 'east')):
        sx0, sx1 = (-5.5 - OVERLAP, -3.0) if side < 0 else (3.0, 5.5 + OVERLAP)
        _solid_box(
            f'Ramp {label} curb shelf',
            sx0,
            sx1,
            LOWER_FLOOR_Y - FLOOR_THICKNESS,
            UPPER_FLOOR_Y,
            -6.5,
            -2.0,
            basalt,
            solids,
        )
        # Visual bronze coping along ramp edge.
        edge_x = side * 3.04
        _trim_box(
            f'Ramp coping {label}',
            edge_x - 0.08,
            edge_x + 0.08,
            UPPER_FLOOR_Y,
            UPPER_FLOOR_Y + 0.06,
            -6.5,
            -2.0,
            bronze,
        )

    # Recessed non-solid amber guide strips down the ramp centerline edges for return legibility.
    slope = (LOWER_FLOOR_Y - UPPER_FLOOR_Y) / (-6.5 - (-2.0))
    for idx in range(5):
        frac = (idx + 0.5) / 5.0
        rz = -2.0 - frac * 4.5
        ry = UPPER_FLOOR_Y + (rz - (-2.0)) * slope + 0.012
        for side in (-1, 1):
            strip = box(
                f'{TRIM_PREFIX}Ramp guide {idx}-{side}',
                (side * 2.55, -rz, ry),
                (0.32, 0.10, 0.016),
                amber,
            )
            strip.rotation_euler.x = -math.atan(slope)

    # Overhead hatch shaft & return landmark directly over HATCH_EXIT_LOCAL (0, 0, 2.2).
    hx, hz = 0.0, 2.2
    cone(f'{TRIM_PREFIX}Hatch shaft collar', (hx, -hz, 3.74), 1.38, 0.24, basalt, top=1.24)
    cone(f'{TRIM_PREFIX}Hatch seal ring', (hx, -hz, 3.63), 1.18, 0.05, amber, top=1.15)
    cone(f'{TRIM_PREFIX}Hatch underside lid', (hx, -hz, 3.59), 1.02, 0.08, bronze, top=0.96)
    # Alloy return ladder stanchions anchored cleanly against the south wall (z = 3.28), clear of landing.
    for side in (-1, 1):
        _trim_box(
            f'Return stanchion {side}',
            side * 0.56 - 0.06,
            side * 0.56 + 0.06,
            UPPER_FLOOR_Y,
            3.72,
            3.18,
            3.36,
            bronze,
        )
    for rung_idx in range(8):
        ry = 0.42 + rung_idx * 0.42
        _trim_box(f'Return rung {rung_idx}', -0.54, 0.54, ry - 0.03, ry + 0.03, 3.22, 3.30, bronze)
    # Warm amber return-route beacon bar on the south wall above the ladder.
    _trim_box('Return beacon bar', -1.4, 1.4, 2.85, 3.00, 3.40, 3.48, amber)

    # Ordered nested ceramic vessels in heated cradles flanking the vestibule and ramp shoulders.
    vessel_spots = [
        (1, -4.3, UPPER_FLOOR_Y, 2.1, 1),
        (2, -4.3, UPPER_FLOOR_Y, 0.1, 1),
        (3, -4.3, UPPER_FLOOR_Y, -3.5, 1),
        (4, 4.3, UPPER_FLOOR_Y, 2.1, -1),
        (5, 4.3, UPPER_FLOOR_Y, 0.1, -1),
        (6, 4.3, UPPER_FLOOR_Y, -3.5, -1),
    ]
    for idx, vx, vy, vz, facing_x in vessel_spots:
        _nested_vessel_cradle(idx, vx, vy, vz, facing_x, pod_mats, solids, breached=False)

    # Warm amber overhead lamps lighting the ordered storage vestibule and descent.
    _lamp(0.0, 3.68, 1.2, 1.5, 0.55, amber)
    _lamp(0.0, 3.68, -2.8, 1.5, 0.55, amber)


def _build_charge_lane(mats, solids):
    """Zone 3: Split-seal corridor and straight unobstructed Charger rush lane."""
    basalt, slate, bronze, ceramic, glaze, _frost, amber, _cold, hollow, _, _ = mats
    pod_mats = (ceramic, glaze, bronze, amber, hollow)

    # Floor y = -1.2, x = -4.6..+4.6, z = -17.5..-6.5; ceiling y = +2.8 (4.0 m clear height).
    _solid_box(
        'Charge lane floor',
        -4.6 - OVERLAP,
        4.6 + OVERLAP,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        LOWER_FLOOR_Y,
        -17.5,
        -6.5,
        slate,
        solids,
    )
    _solid_box(
        'Charge lane ceiling',
        -4.6 - WALL_THICKNESS,
        4.6 + WALL_THICKNESS,
        2.8,
        2.8 + CEILING_THICKNESS,
        -17.5 - WALL_THICKNESS,
        -6.5 + WALL_THICKNESS,
        basalt,
        solids,
    )
    _wall_x(
        'Charge lane west wall',
        -4.6,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.2,
        -17.75,
        -6.25,
        basalt,
        solids,
    )
    _wall_x(
        'Charge lane east wall',
        4.6,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.2,
        -17.75,
        -6.25,
        basalt,
        solids,
    )

    # Structural ceiling ribs framing the straight charge lane.
    for idx, rz in enumerate((-8.2, -11.5, -14.8), start=1):
        _trim_box(
            f'Charge ceiling rib {idx}', -4.55, 4.55, 2.48, 2.80, rz - 0.16, rz + 0.16, bronze
        )
        for side in (-1, 1):
            _trim_box(
                f'Charge wall pilaster {idx}-{side}',
                side * 4.46 - 0.12,
                side * 4.46 + 0.12,
                LOWER_FLOOR_Y,
                2.52,
                rz - 0.16,
                rz + 0.16,
                bronze,
            )

    # Row of split-seal vessels tucked against the side walls (central lane x = -2.8..+2.8 stays clear).
    corridor_vessels = [
        (7, -3.75, -8.5, 1, False, None),
        (8, -3.75, -11.2, 1, True, (0.62, 0.85, 0.35)),
        (9, -3.75, -14.0, 1, True, (0.58, -0.78, -0.40)),
        (10, 3.75, -8.5, -1, True, (-0.60, 0.82, -0.32)),
        (11, 3.75, -11.2, -1, True, (-0.64, -0.80, 0.44)),
        (12, 3.75, -14.0, -1, True, (-0.56, 0.78, -0.25)),
    ]
    for idx, vx, vz, facing_x, breached, pop in corridor_vessels:
        _nested_vessel_cradle(
            idx,
            vx,
            LOWER_FLOOR_Y,
            vz,
            facing_x,
            pod_mats,
            solids,
            breached=breached,
            pop_offset=pop,
        )

    # Flat non-solid floor guide track down the charge lane (height 0.016 m, cannot snag).
    for side in (-1, 1):
        _trim_box(
            f'Charge lane seam {side}',
            side * 2.55 - 0.05,
            side * 2.55 + 0.05,
            LOWER_FLOOR_Y,
            LOWER_FLOOR_Y + 0.016,
            -17.0,
            -7.0,
            bronze,
        )

    # Amber lamp at the south end of the lane; north end transitions to dimmer shadow.
    _lamp(0.0, 2.68, -9.8, 1.4, 0.50, amber)
    # South-facing return marker above the transition back into the charge lane from the fin gallery.
    _trim_box('Charge return header', -2.4, 2.4, 2.38, 2.52, -17.52, -17.44, amber)


def _build_cold_fin_gallery(mats, solids):
    """Zone 4: Cold storage fin gallery with staggered solid fins that block spit."""
    basalt, slate, bronze, _ceramic, _glaze, frost, amber, cold_glow, _, _, _ = mats

    # Widened vault: x = -7.0..+7.0, z = -26.5..-17.5, floor y = -1.2, ceiling y = +3.4 (4.6 m clear).
    _solid_box(
        'Fin gallery floor',
        -7.0 - OVERLAP,
        7.0 + OVERLAP,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        LOWER_FLOOR_Y,
        -26.5,
        -17.5,
        slate,
        solids,
    )
    _solid_box(
        'Fin gallery ceiling',
        -7.0 - WALL_THICKNESS,
        7.0 + WALL_THICKNESS,
        3.4,
        3.4 + CEILING_THICKNESS,
        -26.5 - WALL_THICKNESS,
        -17.5 + WALL_THICKNESS,
        basalt,
        solids,
    )
    _wall_x(
        'Fin gallery west wall',
        -7.0,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.8,
        -26.75,
        -17.25,
        basalt,
        solids,
    )
    _wall_x(
        'Fin gallery east wall',
        7.0,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.8,
        -26.75,
        -17.25,
        basalt,
        solids,
    )
    # South shoulders connecting 14.0 m fin gallery to 9.2 m charge lane at z = -17.5.
    _wall_z(
        'Fin gallery south-west shoulder',
        -17.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.8,
        -7.4,
        -4.6,
        basalt,
        solids,
    )
    _wall_z(
        'Fin gallery south-east shoulder',
        -17.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        3.8,
        4.6,
        7.4,
        basalt,
        solids,
    )

    # Three staggered solid cold storage fins rising from floor (-1.2) to +1.8 (3.0 m tall).
    # Each solid baffle matches visual cover and leaves >= 2.6 m weave & flank clearances.
    fins = [
        ('Cold fin west-south', -3.4, -1.0, -20.2, -19.4),
        ('Cold fin east-mid', 1.0, 3.6, -22.6, -21.8),
        ('Cold fin west-north', -3.8, -1.2, -25.0, -24.2),
    ]
    for idx, (name, x0, x1, z0, z1) in enumerate(fins, start=1):
        _solid_box(name, x0, x1, LOWER_FLOOR_Y, 1.8, z0, z1, frost, solids)
        # Overhead alloy manifold collar linking fin top into the ceiling cooling trunk (above head height).
        cx = (x0 + x1) * 0.5
        cz = (z0 + z1) * 0.5
        _trim_box(
            f'Fin manifold {idx}', cx - 0.35, cx + 0.35, 1.80, 3.40, cz - 0.24, cz + 0.24, bronze
        )
        # Flush vertical radiator louver ribs & cold status strip on both faces (<= 0.05 m proud).
        for face_z in (z0 - 0.03, z1 + 0.03):
            _trim_box(
                f'Fin glow {idx}-{face_z:.2f}',
                x0 + 0.25,
                x1 - 0.25,
                0.70,
                0.86,
                face_z - 0.02,
                face_z + 0.02,
                cold_glow,
            )
            for rib_frac in (0.2, 0.5, 0.8):
                rx = x0 + (x1 - x0) * rib_frac
                _trim_box(
                    f'Fin rib {idx}-{face_z:.2f}-{rib_frac:.1f}',
                    rx - 0.05,
                    rx + 0.05,
                    LOWER_FLOOR_Y + 0.15,
                    1.68,
                    face_z - 0.03,
                    face_z + 0.03,
                    bronze,
                )

    # Perimeter wall cooling manifolds (tucked within 0.38 m of side walls).
    for side in (-1, 1):
        wx = side * 6.76
        for idx, mz in enumerate((-19.8, -22.2, -24.6), start=1):
            _trim_box(
                f'Wall manifold {side}-{idx}',
                wx - 0.22,
                wx + 0.22,
                LOWER_FLOOR_Y,
                3.2,
                mz - 0.35,
                mz + 0.35,
                bronze,
            )
            _trim_box(
                f'Wall manifold glow {side}-{idx}',
                wx - side * 0.23 - 0.02,
                wx - side * 0.23 + 0.02,
                0.8,
                1.6,
                mz - 0.12,
                mz + 0.12,
                cold_glow,
            )

    # One recessed amber ceiling lamp near the south entry to bridge warm and cold zones.
    _lamp(0.0, 3.28, -19.0, 1.2, 0.45, amber)


def _add_burrow_mouth(idx, x, y, z, yaw, mats):
    """Add a visual-only organic burrow mouth overtaking the wall face."""
    basalt, chitin, hollow, egg_sac = mats
    # Dark recessed tunnel opening.
    ring_segs = 8
    for seg in range(ring_segs):
        angle = math.tau * seg / ring_segs
        lx = math.cos(angle) * 1.15
        ly = math.sin(angle) * 0.92 + 0.95
        if ly < 0.05:
            continue
        wx = x + math.cos(yaw) * lx
        wz = z - math.sin(yaw) * lx
        plate = ico(
            f'{TRIM_PREFIX}Burrow collar {idx}-{seg}',
            (wx, -wz, y + ly),
            (0.42, 0.34, 0.36),
            chitin if seg % 2 == 0 else basalt,
            1,
        )
        plate.rotation_euler.z = yaw + angle * 0.25

    tunnel = cone(
        f'{TRIM_PREFIX}Burrow hollow {idx}',
        (x, -z, y + 0.92),
        1.02,
        0.26,
        hollow,
        top=0.88,
    )
    tunnel.rotation_euler = (math.pi * 0.5, 0.0, yaw)

    # Subtle translucent egg nodes tucked into the outer collar rim.
    for side in (-1, 1):
        ex = x + math.cos(yaw) * (side * 1.25)
        ez = z - math.sin(yaw) * (side * 1.25)
        ico(
            f'{TRIM_PREFIX}Burrow egg {idx}-{side}',
            (ex, -ez, y + 0.34),
            (0.28, 0.24, 0.34),
            egg_sac,
            1,
        )


def _add_egg_cluster(idx, x, floor_y, z, egg_sac, chitin, rng):
    """Place a cluster of translucent faceted egg sacs on a low chitin mat (non-solid)."""
    # Thin chitin base mat.
    ico(
        f'{TRIM_PREFIX}Egg mat {idx}',
        (x, -z, floor_y + 0.06),
        (0.95, 0.85, 0.09),
        chitin,
        1,
    )
    offsets = [
        (0.0, 0.0, 0.38, (0.30, 0.28, 0.42)),
        (-0.36, 0.22, 0.28, (0.24, 0.22, 0.32)),
        (0.38, 0.18, 0.26, (0.22, 0.24, 0.30)),
        (0.10, -0.34, 0.30, (0.25, 0.22, 0.34)),
        (-0.28, -0.28, 0.22, (0.20, 0.18, 0.26)),
    ]
    for sub, (ox, oz, oy, scale) in enumerate(offsets, start=1):
        egg = ico(
            f'{TRIM_PREFIX}Egg sac {idx}-{sub}',
            (x + ox, -(z + oz), floor_y + oy),
            scale,
            egg_sac,
            2,
        )
        egg.rotation_euler = (
            rng.uniform(-0.22, 0.22),
            rng.uniform(-0.22, 0.22),
            rng.uniform(0.0, math.tau),
        )


def _add_shed_plate(idx, x, floor_y, z, yaw, scale_xy, chitin):
    """Place a low-profile non-solid moulted roach carapace plate on the floor."""
    plate = ico(
        f'{TRIM_PREFIX}Shed plate {idx}',
        (x, -z, floor_y + 0.045),
        (scale_xy, scale_xy * 0.68, 0.075),
        chitin,
        1,
    )
    plate.rotation_euler = (0.08, -0.06, yaw)


def _build_infestation_vault(mats, solids, rng):
    """Zone 5: Infestation vault with mixed-fight cover, egg clusters, shed plates, and burrows."""
    basalt, slate, bronze, _ceramic, _glaze, frost, _amber, _cold, hollow, chitin, egg_sac = mats

    # Compact mixed-fight vault: x = -7.5..+7.5, z = -36.5..-26.5, floor y = -1.2, ceiling y = +3.8.
    _solid_box(
        'Infestation vault floor',
        -7.5 - OVERLAP,
        7.5 + OVERLAP,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        LOWER_FLOOR_Y,
        -36.5 - OVERLAP,
        -26.5,
        slate,
        solids,
    )
    _solid_box(
        'Infestation vault ceiling',
        -7.5 - WALL_THICKNESS,
        7.5 + WALL_THICKNESS,
        3.8,
        3.8 + CEILING_THICKNESS,
        -36.5 - WALL_THICKNESS,
        -26.5 + WALL_THICKNESS,
        basalt,
        solids,
    )
    _wall_x(
        'Infestation vault west wall',
        -7.5,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -36.75,
        -26.25,
        basalt,
        solids,
    )
    _wall_x(
        'Infestation vault east wall',
        7.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -36.75,
        -26.25,
        basalt,
        solids,
    )
    _wall_z(
        'Infestation vault north wall',
        -36.5,
        -1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -7.8,
        7.8,
        basalt,
        solids,
    )
    # Short south shoulders bridging 15.0 m vault to 14.0 m fin gallery at z = -26.5.
    _wall_z(
        'Infestation vault south-west shoulder',
        -26.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        -7.8,
        -7.0,
        basalt,
        solids,
    )
    _wall_z(
        'Infestation vault south-east shoulder',
        -26.5,
        1,
        LOWER_FLOOR_Y - FLOOR_THICKNESS,
        4.2,
        7.0,
        7.8,
        basalt,
        solids,
    )

    # Two substantial mid-room cover stanchions for the mixed fight (matching visual & collision).
    # Leaves generous >= 3.0 m lateral lanes on west (x=-5.6), center (x=0.0), and east (x=+5.6).
    covers = [
        ('Vault cover west', -3.8, -2.2, -31.8, -30.4),
        ('Vault cover east', 2.4, 4.0, -30.2, -28.8),
    ]
    for idx, (name, x0, x1, z0, z1) in enumerate(covers, start=1):
        _solid_box(name, x0, x1, LOWER_FLOOR_Y, 1.0, z0, z1, frost, solids)
        # Salvaged alloy corner caps flush on top of each cover bulkhead.
        _trim_box(
            f'Vault cover cap {idx}', x0 - 0.03, x1 + 0.03, 0.96, 1.06, z0 - 0.03, z1 + 0.03, bronze
        )

    # Overhead arched ceiling ribs partially overtaken by dark chitin tendrils.
    for idx, rz in enumerate((-28.5, -32.0, -35.0), start=1):
        _trim_box(f'Vault ceiling rib {idx}', -7.4, 7.4, 3.45, 3.80, rz - 0.20, rz + 0.20, bronze)
    # Organic chitin creeping ridges climbing the north wall and arching over the burrows.
    for idx, (tx, ty, tz, scale) in enumerate(
        (
            (-5.8, 1.4, -36.35, (0.55, 0.28, 1.35)),
            (-2.1, 1.9, -36.35, (0.62, 0.26, 1.20)),
            (2.1, 1.9, -36.35, (0.62, 0.26, 1.20)),
            (5.8, 1.4, -36.35, (0.55, 0.28, 1.35)),
            (0.0, 2.5, -36.35, (1.40, 0.30, 0.55)),
        ),
        start=1,
    ):
        ridge = ico(f'{TRIM_PREFIX}Chitin growth {idx}', (tx, -tz, ty), scale, chitin, 1)
        ridge.rotation_euler.z = 0.18 if idx % 2 else -0.18

    # Burrows overtaking the north wall and east flank (visual-only, backed by solid walls).
    burrow_mats = (basalt, chitin, hollow, egg_sac)
    _add_burrow_mouth(1, -4.2, LOWER_FLOOR_Y, -36.35, 0.0, burrow_mats)
    _add_burrow_mouth(2, 0.0, LOWER_FLOOR_Y, -36.35, 0.0, burrow_mats)
    _add_burrow_mouth(3, 4.2, LOWER_FLOOR_Y, -36.35, 0.0, burrow_mats)
    _add_burrow_mouth(4, 7.35, LOWER_FLOOR_Y, -33.2, math.pi * 0.5, burrow_mats)

    # Translucent egg clusters tucked into the north corners and beside cover bases.
    egg_spots = [
        (1, -6.2, -35.1),
        (2, 6.2, -35.1),
        (3, -6.3, -29.4),
        (4, 6.2, -27.8),
        (5, -2.2, -35.4),
        (6, 2.2, -35.4),
    ]
    for idx, ex, ez in egg_spots:
        _add_egg_cluster(idx, ex, LOWER_FLOOR_Y, ez, egg_sac, chitin, rng)

    # Non-solid shed carapace plates scattered near burrows and along outer lanes.
    shed_spots = [
        (1, -5.2, -33.6, 0.4, 0.42),
        (2, -1.6, -34.2, -0.7, 0.36),
        (3, 1.8, -34.5, 1.1, 0.40),
        (4, 5.4, -32.0, -0.3, 0.38),
        (5, -4.8, -28.4, 0.8, 0.34),
        (6, 4.6, -27.6, -1.2, 0.35),
        (7, 0.4, -30.0, 0.2, 0.32),
        (8, -0.9, -27.4, -0.5, 0.30),
    ]
    for idx, sx, sz, yaw, size in shed_spots:
        _add_shed_plate(idx, sx, LOWER_FLOOR_Y, sz, yaw, size, chitin)


def build():
    """Build the alien inn cellar visual and collision geometry; return solid collider names."""
    basalt = material('Cellar basalt', (0.072, 0.085, 0.115))
    slate = material('Cellar floor slate', (0.095, 0.120, 0.155), metal=0.10)
    bronze = material('Cellar alloy bronze', (0.26, 0.21, 0.14), metal=0.55)
    ceramic = material('Cellar basalt ceramic', (0.145, 0.202, 0.248), metal=0.12)
    glaze = material('Cellar seal glaze', (0.235, 0.330, 0.365), metal=0.14)
    frost = material('Cellar frost alloy', (0.20, 0.31, 0.39), metal=0.35)
    amber = material('Cellar amber glow', (1.0, 0.58, 0.20), emission=3.5)
    cold_glow = material('Cellar cold glow', (0.28, 0.72, 0.80), emission=1.8)
    hollow = material('Cellar breach hollow', (0.020, 0.025, 0.038))
    chitin = material('Cellar chitin', (0.115, 0.095, 0.145), metal=0.18)

    egg_sac = material('Cellar egg sac', (0.62, 0.44, 0.18), emission=0.32)
    egg_bsdf = egg_sac.node_tree.nodes.get('Principled BSDF')
    egg_bsdf.inputs['Roughness'].default_value = 0.28
    if 'Transmission Weight' in egg_bsdf.inputs:
        egg_bsdf.inputs['Transmission Weight'].default_value = 0.55

    mats = (
        basalt,
        slate,
        bronze,
        ceramic,
        glaze,
        frost,
        amber,
        cold_glow,
        hollow,
        chitin,
        egg_sac,
    )
    solids = set()
    rng = random.Random(667)

    _build_hatch_vestibule_and_ramp(mats, solids)
    _build_charge_lane(mats, solids)
    _build_cold_fin_gallery(mats, solids)
    _build_infestation_vault(mats, solids, rng)
    return solids
