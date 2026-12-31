"""Build the multi-level Old Relay underground Survey complex visual and collision geometry.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y), matching
inn_cellar.py and worm_nest_interior.py. The facility descends north (-Z) from
the Upper Airlock Vestibule (y = 0.0) into the Relay Concourse (y = -1.8), then
branches east into the Maintenance & Generator loop (dropping to y = -3.4),
west into Survey Crew Quarters, a Fractured Ice Breach, and an Archive
Observation Alcove, and north through the Archive Gate Passage to the Grand
Archive Vault (y = -1.8, central Survey Dais at y = -1.2).
"""

import math
from itertools import pairwise

import bmesh
import bpy
from asset_helpers import box, cone, ico, material
from mathutils import Vector

SOLID_PREFIX = 'Old relay solid '
TRIM_PREFIX = 'Old relay trim '

UPPER_Y = 0.0
MAIN_Y = -1.8
LOWER_Y = -3.4
DAIS_Y = -1.2

FLOOR_THICKNESS = 0.6
WALL_THICKNESS = 0.9
CEILING_THICKNESS = 0.7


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


def _build_ramp_z(name, x0, x1, z_start, y_start, z_end, y_end, base_y, mat, solids):
    """Build a watertight Z-running solid ramp meeting adjacent floors flush."""
    verts = [
        (x0, -z_start, y_start),
        (x0, -z_end, y_end),
        (x1, -z_start, y_start),
        (x1, -z_end, y_end),
        (x0, -z_start, base_y),
        (x0, -z_end, base_y),
        (x1, -z_start, base_y),
        (x1, -z_end, base_y),
    ]
    faces = [
        (0, 1, 3, 2),
        (4, 6, 7, 5),
        (0, 4, 5, 1),
        (2, 3, 7, 6),
        (0, 2, 6, 4),
        (1, 5, 7, 3),
    ]
    return _solid_mesh(name, verts, faces, mat, solids)


def _build_ramp_x(name, z0, z1, x_start, y_start, x_end, y_end, base_y, mat, solids):
    """Build a watertight X-running solid ramp meeting adjacent floors flush."""
    verts = [
        (x_start, -z0, y_start),
        (x_end, -z0, y_end),
        (x_start, -z1, y_start),
        (x_end, -z1, y_end),
        (x_start, -z0, base_y),
        (x_end, -z0, base_y),
        (x_start, -z1, base_y),
        (x_end, -z1, base_y),
    ]
    faces = [
        (0, 1, 3, 2),
        (4, 6, 7, 5),
        (0, 4, 5, 1),
        (2, 3, 7, 6),
        (0, 2, 6, 4),
        (1, 5, 7, 3),
    ]
    return _solid_mesh(name, verts, faces, mat, solids)


def _solid_mesh(name, verts, faces, mat, solids):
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


def _lamp(x, y, z, facing_axis, facing_sign, tube_mat, rib_mat):
    """Place a wall lamp whose tube name binds ambient lamp-dust motes."""
    if facing_axis == 'x':
        hx, hz = x + facing_sign * 0.14, z
        tx, tz = x + facing_sign * 0.27, z
        hsize = (0.30, 0.58, 0.90)
        tsize = (0.16, 0.34, 0.70)
    else:
        hx, hz = x, z + facing_sign * 0.14
        tx, tz = x, z + facing_sign * 0.27
        hsize = (0.58, 0.30, 0.90)
        tsize = (0.34, 0.16, 0.70)
    box('Relay lamp housing', (hx, -hz, y), hsize, rib_mat)
    box('Relay lamp tube', (tx, -tz, y), tsize, tube_mat)


def _build_damaged_conduit(wall_x, z_center, floor_y, rib, etched, floor):
    """Build the torn geothermal/feed conduit motif along an X-facing wall."""
    inner_sign = -1.0 if wall_x > 0 else 1.0
    cx = wall_x + inner_sign * 0.22
    for offset, length in ((-1.30, 1.50), (1.30, 1.50)):
        _trim_box(
            f'Broken conduit {wall_x:.1f} {offset:+.1f}',
            cx - 0.08,
            cx + 0.08,
            floor_y + 1.48,
            floor_y + 1.62,
            z_center + offset - length * 0.5,
            z_center + offset + length * 0.5,
            rib,
        )
    for offset in (-0.58, 0.58):
        _trim_box(
            f'Conduit ferrule {wall_x:.1f} {offset:+.1f}',
            cx - 0.11,
            cx + 0.11,
            floor_y + 1.43,
            floor_y + 1.67,
            z_center + offset - 0.05,
            z_center + offset + 0.05,
            floor,
        )
    for idx, (level, drop, end_z) in enumerate(((1.51, 0.36, -0.18), (1.60, 0.20, 0.14)), start=1):
        start = Vector((cx + inner_sign * 0.06, -(z_center - 0.52), floor_y + level))
        end = Vector((cx + inner_sign * 0.14, -(z_center + end_z), floor_y + level - drop))
        delta = end - start
        wire = box(
            f'{TRIM_PREFIX}Torn feed {wall_x:.1f} {idx}',
            (start + end) * 0.5,
            (0.05, 0.05, delta.length),
            etched,
        )
        wire.rotation_mode = 'QUATERNION'
        wire.rotation_quaternion = delta.to_track_quat('Z', 'Y')


def _build_vestibule_and_ramp(mats, solids):
    """Zones 1 & 2: Upper Airlock Vestibule (y = 0.0) and Grand Descent Ramp (y = 0.0 -> -1.8)."""
    rock, floor, rib, etched, _amber, cyan, _ice, _spore, _hollow = mats

    # Zone 1: Upper Airlock Vestibule.
    _solid_box(
        'Vestibule floor',
        -4.0,
        4.0,
        UPPER_Y - FLOOR_THICKNESS,
        UPPER_Y,
        -8.0,
        2.5,
        floor,
        solids,
    )
    _solid_box(
        'Vestibule ceiling',
        -4.9,
        4.9,
        4.6,
        4.6 + CEILING_THICKNESS,
        -8.0,
        3.4,
        rock,
        solids,
    )
    _wall_z('Vestibule south wall', 2.5, 1, -2.4, 5.0, -4.9, 4.9, rock, solids)
    _wall_x('Vestibule west wall', -4.0, -1, -2.4, 8.0, -15.0, 2.5, rock, solids)
    _wall_x('Vestibule east wall', 4.0, 1, -2.4, 8.0, -15.0, 2.5, rock, solids)

    # Overhead return hatch collar centered over (-1.25, 0.0, -1.15).
    hx, hz = -1.25, -1.15
    cone(f'{TRIM_PREFIX}Hatch shaft collar', (hx, -hz, 4.55), 1.38, 0.24, rock, top=1.24)
    cone(f'{TRIM_PREFIX}Hatch seal ring', (hx, -hz, 4.44), 1.18, 0.05, cyan, top=1.15)
    # Non-solid alloy wall ladder rungs on south wall at x = -1.25, z = +2.35.
    for side in (-1, 1):
        _trim_box(
            f'Hatch ladder stanchion {side}',
            hx + side * 0.44 - 0.05,
            hx + side * 0.44 + 0.05,
            UPPER_Y,
            4.55,
            2.28,
            2.42,
            rib,
        )
    for rung_idx in range(10):
        ry = 0.42 + rung_idx * 0.40
        _trim_box(
            f'Hatch ladder rung {rung_idx}',
            hx - 0.42,
            hx + 0.42,
            ry - 0.025,
            ry + 0.025,
            2.31,
            2.39,
            rib,
        )

    # Three structural alloy bulkhead arches and recessed side locker bays.
    for idx, az in enumerate((1.0, -3.5, -7.6), start=1):
        _trim_box(f'Vestibule arch top {idx}', -3.98, 3.98, 4.25, 4.60, az - 0.18, az + 0.18, rib)
        for side in (-1, 1):
            px = side * 3.84
            _trim_box(
                f'Vestibule arch leg {idx} {side}',
                px - 0.16,
                px + 0.16,
                UPPER_Y,
                4.25,
                az - 0.18,
                az + 0.18,
                rib,
            )
    for idx, (side, lz) in enumerate(((-1, -1.6), (-1, -4.6), (1, -1.6), (1, -5.2)), start=1):
        x0, x1 = (-4.0, -3.48) if side < 0 else (3.48, 4.0)
        _solid_box(
            f'Vestibule locker {idx}', x0, x1, UPPER_Y, 1.95, lz - 0.72, lz + 0.72, rib, solids
        )
        inward_x = x1 + 0.01 if side < 0 else x0 - 0.01
        _trim_box(
            f'Vestibule locker seam {idx}',
            inward_x - 0.015,
            inward_x + 0.015,
            0.35,
            1.65,
            lz - 0.04,
            lz + 0.04,
            etched,
        )

    # Subtle cyan floor perimeter trim in vestibule.
    for side in (-1, 1):
        _trim_box(
            f'Vestibule floor trim {side}',
            side * 3.30 - 0.06,
            side * 3.30 + 0.06,
            UPPER_Y,
            UPPER_Y + 0.016,
            -7.9,
            2.2,
            etched,
        )
    _trim_box('Vestibule center trace', -0.07, 0.07, UPPER_Y, UPPER_Y + 0.016, -8.0, 2.0, cyan)

    # Solid lectern plinth for the Airlock Duty Slate at (-3.1, 0.0, -6.4).
    _solid_box(
        'Airlock slate lectern',
        -3.36,
        -2.84,
        UPPER_Y,
        UPPER_Y + 0.88,
        -6.62,
        -6.18,
        rib,
        solids,
    )
    slate_top = box(
        f'{TRIM_PREFIX}Airlock duty slate', (-3.1, 6.4, UPPER_Y + 0.94), (0.44, 0.34, 0.06), cyan
    )
    slate_top.rotation_euler.x = -0.22

    # Zone 2: Grand Descent Ramp (z = -8.0..-15.0, y = 0.0 -> -1.8).
    _solid_box(
        'Grand descent ceiling',
        -4.9,
        4.9,
        7.5,
        7.5 + CEILING_THICKNESS,
        -15.0,
        -8.0,
        rock,
        solids,
    )
    _wall_z('Grand descent fascia', -8.0, 1, 4.6, 8.2, -4.9, 4.9, rock, solids)
    _build_ramp_z(
        'Grand descent ramp',
        -3.2,
        3.2,
        -8.0,
        UPPER_Y,
        -15.0,
        MAIN_Y,
        MAIN_Y - FLOOR_THICKNESS,
        floor,
        solids,
    )
    # Flanking curb parapets and low cyan guide bollards.
    slope = (MAIN_Y - UPPER_Y) / (-15.0 - (-8.0))
    for side, label in ((-1, 'west'), (1, 'east')):
        px0, px1 = (-4.0, -3.2) if side < 0 else (3.2, 4.0)
        _solid_box(
            f'Grand descent parapet {label}',
            px0,
            px1,
            MAIN_Y - FLOOR_THICKNESS,
            UPPER_Y + 0.15,
            -15.0,
            -8.0,
            rib,
            solids,
        )
        bx = (px0 + px1) * 0.5
        for idx, bz in enumerate((-9.2, -11.5, -13.8), start=1):
            _trim_box(
                f'Descent bollard {label} {idx}',
                bx - 0.11,
                bx + 0.11,
                UPPER_Y + 0.15,
                UPPER_Y + 0.62,
                bz - 0.11,
                bz + 0.11,
                rib,
            )
            _trim_box(
                f'Descent bollard lamp {label} {idx}',
                bx - 0.125,
                bx + 0.125,
                UPPER_Y + 0.44,
                UPPER_Y + 0.56,
                bz - 0.125,
                bz + 0.125,
                cyan,
            )
        # Sloped cyan floor guide bars along x = +/-2.8.
        for idx in range(6):
            frac = (idx + 0.5) / 6.0
            rz = -8.0 - frac * 7.0
            ry = UPPER_Y + (rz - (-8.0)) * slope + 0.014
            bar = box(
                f'{TRIM_PREFIX}Descent guide {label} {idx}',
                (side * 2.8, -rz, ry),
                (0.14, 0.52, 0.018),
                cyan,
            )
            bar.rotation_euler.x = -math.atan(slope)


def _build_concourse(mats, solids):
    """Zone 3: Monumental Relay Concourse (y = -1.8, ceiling y = 7.5)."""
    rock, floor, rib, etched, amber, cyan, ice, _spore, _hollow = mats

    _solid_box(
        'Concourse floor',
        -11.25,
        11.25,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -33.0,
        -15.0,
        floor,
        solids,
    )
    _solid_box(
        'Concourse ceiling',
        -11.9,
        11.9,
        7.5,
        7.5 + CEILING_THICKNESS,
        -33.9,
        -15.0,
        rock,
        solids,
    )
    # South shoulders framing the Grand Descent opening (x = -4.0..+4.0).
    _wall_z('Concourse south-west shoulder', -15.0, 1, -2.4, 8.0, -11.9, -4.0, rock, solids)
    _wall_z('Concourse south-east shoulder', -15.0, 1, -2.4, 8.0, 4.0, 11.9, rock, solids)
    # North shoulders flanking the 4.8 m Archive Gate Passage (x = -2.4..+2.4).
    _wall_z('Concourse north-west shoulder', -33.0, -1, -2.4, 8.0, -11.9, -2.4, rock, solids)
    _wall_z('Concourse north-east shoulder', -33.0, -1, -2.4, 8.0, 2.4, 11.9, rock, solids)

    # West wall with 6.0 m portal (z = -26.0..-20.0) into Survey Crew Quarters.
    _wall_x('Concourse west-south wall', -11.0, -1, -2.4, 8.0, -20.0, -14.8, rock, solids)
    _wall_x('Concourse west-north wall', -11.0, -1, -2.4, 8.0, -33.2, -26.0, rock, solids)
    _solid_box('Concourse west portal header', -11.9, -11.0, 3.2, 8.0, -26.2, -19.8, rock, solids)

    # East wall with SE portal (z = -24.0..-18.0) and NE shortcut portal (z = -32.2..-28.2).
    _wall_x('Concourse east-south corner', 11.0, 1, -2.4, 8.0, -18.0, -14.8, rock, solids)
    _wall_x('Concourse east center pier', 11.0, 1, -2.4, 8.0, -28.2, -24.0, rock, solids)
    _wall_x('Concourse east-north corner', 11.0, 1, -2.4, 8.0, -33.2, -32.2, rock, solids)
    _solid_box('Concourse se portal header', 11.0, 11.9, 2.8, 8.0, -24.2, -17.8, rock, solids)
    _solid_box('Concourse ne portal header', 11.0, 11.9, 4.4, 8.0, -32.4, -28.0, rock, solids)

    # Four towering Relay Signal Pylons with stepped bases and luminous cyan vertical bars.
    for idx, (px, pz) in enumerate(
        ((-5.2, -21.0), (5.2, -21.0), (-5.2, -28.5), (5.2, -28.5)), start=1
    ):
        _solid_box(
            f'Concourse pylon {idx}',
            px - 0.75,
            px + 0.75,
            MAIN_Y,
            7.5,
            pz - 0.75,
            pz + 0.75,
            rib,
            solids,
        )
        _trim_box(
            f'Concourse pylon base {idx}',
            px - 0.92,
            px + 0.92,
            MAIN_Y,
            MAIN_Y + 0.42,
            pz - 0.92,
            pz + 0.92,
            rock,
        )
        _trim_box(
            f'Concourse pylon collar {idx}',
            px - 0.88,
            px + 0.88,
            6.85,
            7.5,
            pz - 0.88,
            pz + 0.88,
            etched,
        )
        for side_idx, (ox, oz, sx, sz) in enumerate(
            (
                (0.0, 0.77, 0.14, 0.05),
                (0.0, -0.77, 0.14, 0.05),
                (0.77, 0.0, 0.05, 0.14),
                (-0.77, 0.0, 0.05, 0.14),
            ),
            start=1,
        ):
            _trim_box(
                f'Concourse pylon glow {idx}-{side_idx}',
                px + ox - sx * 0.5,
                px + ox + sx * 0.5,
                MAIN_Y + 0.8,
                6.3,
                pz + oz - sz * 0.5,
                pz + oz + sz * 0.5,
                cyan,
            )

    # Five vaulted alloy ceiling ribs.
    for idx, rz in enumerate((-17.5, -21.0, -24.75, -28.5, -31.5), start=1):
        _trim_box(f'Concourse ceiling rib {idx}', -11.0, 11.0, 6.9, 7.5, rz - 0.24, rz + 0.24, rib)

    # Floor conduit traces: central cyan spine, amber east branch, cyan-frost west branch.
    _trim_box('Concourse spine trace', -0.10, 0.10, MAIN_Y, MAIN_Y + 0.018, -33.0, -15.0, cyan)
    _trim_box('Concourse east trace', 0.10, 11.0, MAIN_Y, MAIN_Y + 0.018, -21.12, -20.88, amber)
    _trim_box('Concourse west trace', -11.0, -0.10, MAIN_Y, MAIN_Y + 0.018, -23.10, -22.90, etched)
    for side in (-1, 1):
        _trim_box(
            f'Concourse perimeter seam {side}',
            side * 10.2 - 0.06,
            side * 10.2 + 0.06,
            MAIN_Y,
            MAIN_Y + 0.016,
            -32.6,
            -15.4,
            etched,
        )

    # Portal frame collars marking the three wing routes.
    _trim_box('Concourse se portal trim', 10.90, 11.06, MAIN_Y, 2.8, -24.1, -23.9, amber)
    _trim_box('Concourse se portal trim north', 10.90, 11.06, MAIN_Y, 2.8, -18.1, -17.9, amber)
    _trim_box('Concourse se portal lintel', 10.88, 11.06, 2.68, 2.86, -24.1, -17.9, amber)
    _trim_box('Concourse ne portal lintel', 10.88, 11.06, 4.26, 4.44, -32.3, -28.1, amber)
    _trim_box('Concourse west portal lintel', -11.06, -10.88, 3.06, 3.24, -26.1, -19.9, cyan)

    # Ice crystal intrusions tucked into west corners.
    for idx, (cx, cz, cy, rad, height, pitch) in enumerate(
        (
            (-10.3, -16.8, MAIN_Y + 0.55, 0.36, 1.35, 0.22),
            (-10.55, -17.5, MAIN_Y + 0.38, 0.28, 0.96, -0.26),
            (-10.3, -31.2, MAIN_Y + 0.58, 0.38, 1.40, -0.20),
            (-10.55, -30.5, MAIN_Y + 0.40, 0.26, 0.92, 0.24),
        ),
        start=1,
    ):
        crystal = cone(f'{TRIM_PREFIX}Concourse crystal {idx}', (cx, -cz, cy), rad, height, ice)
        crystal.rotation_euler.y = pitch


def _build_east_wing(mats, solids):
    """Zone 4: East Conduit Corridor, Lower Generator Vault, Control Deck, and Service Return."""
    rock, floor, rib, etched, amber, _cyan, _ice, _spore, _hollow = mats

    # 4A. East Conduit Corridor (y = -1.8, ceiling y = 2.8).
    _solid_box(
        'Conduit corridor floor',
        11.0,
        24.0,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -24.25,
        -17.75,
        floor,
        solids,
    )
    _solid_box(
        'Conduit corridor ceiling',
        11.0,
        24.0,
        2.8,
        2.8 + CEILING_THICKNESS,
        -24.9,
        -17.1,
        rock,
        solids,
    )
    _wall_z('Conduit corridor south wall', -18.0, 1, -2.4, 3.4, 11.0, 24.2, rock, solids)
    _wall_z('Conduit corridor north wall', -24.0, -1, -2.4, 3.4, 11.0, 24.2, rock, solids)

    # Two staggered solid Capacitor Baffles.
    for idx, (label, x0, x1, z0, z1) in enumerate(
        (
            ('west', 14.5, 15.6, -23.8, -21.8),
            ('east', 19.4, 20.5, -20.2, -18.2),
        ),
        start=1,
    ):
        _solid_box(f'Conduit baffle {label}', x0, x1, MAIN_Y, 0.4, z0, z1, rib, solids)
        _trim_box(
            f'Conduit baffle glow {idx}',
            x0 - 0.03,
            x1 + 0.03,
            MAIN_Y + 1.55,
            MAIN_Y + 1.72,
            z0 + 0.25,
            z1 - 0.25,
            amber,
        )
        _trim_box(
            f'Conduit baffle cap {idx}',
            x0 - 0.04,
            x1 + 0.04,
            0.34,
            0.46,
            z0 - 0.04,
            z1 + 0.04,
            etched,
        )

    for idx, gx in enumerate((12.4, 14.0, 16.4, 18.2, 21.2, 22.8), start=1):
        _trim_box(
            f'Conduit guide light {idx}',
            gx - 0.34,
            gx + 0.34,
            MAIN_Y,
            MAIN_Y + 0.022,
            -21.08,
            -20.92,
            amber,
        )
    for idx, rx in enumerate((13.5, 17.5, 21.5), start=1):
        _trim_box(f'Conduit ceiling rib {idx}', rx - 0.16, rx + 0.16, 2.48, 2.8, -24.0, -18.0, rib)
        _trim_box(
            f'Conduit upper pipe {idx}',
            rx - 1.8,
            rx + 1.8,
            2.30,
            2.46,
            -23.75,
            -23.52,
            etched,
        )

    # 4B. East Descent Ramp (x = 24.0..30.0, z = -24.0..-18.0, y = -1.8 -> -3.4).
    _build_ramp_x(
        'East descent ramp',
        -24.0,
        -18.0,
        24.0,
        MAIN_Y,
        30.0,
        LOWER_Y,
        LOWER_Y - FLOOR_THICKNESS,
        floor,
        solids,
    )
    _solid_box(
        'East descent ceiling',
        24.0,
        30.0,
        4.8,
        4.8 + CEILING_THICKNESS,
        -24.9,
        -17.1,
        rock,
        solids,
    )
    _wall_x('East descent fascia', 24.0, -1, 2.8, 5.5, -24.9, -17.1, rock, solids)
    _wall_z('East descent south wall', -18.0, 1, -4.0, 5.2, 24.0, 30.2, rock, solids)
    _wall_z('East descent north wall', -24.0, -1, -4.0, 5.2, 24.0, 30.2, rock, solids)
    east_slope = (LOWER_Y - MAIN_Y) / (30.0 - 24.0)
    for side_label, gz in (('south', -18.55), ('north', -23.45)):
        for idx in range(5):
            frac = (idx + 0.5) / 5.0
            rx = 24.0 + frac * 6.0
            ry = MAIN_Y + (rx - 24.0) * east_slope + 0.014
            bar = box(
                f'{TRIM_PREFIX}East ramp guide {side_label} {idx}',
                (rx, -gz, ry),
                (0.50, 0.14, 0.018),
                amber,
            )
            bar.rotation_euler.y = -math.atan(east_slope)

    # 4C. Lower Generator Vault (y = -3.4, ceiling y = 4.8).
    _solid_box(
        'Generator vault floor',
        30.0,
        42.25,
        LOWER_Y - FLOOR_THICKNESS,
        LOWER_Y,
        -38.25,
        -16.75,
        floor,
        solids,
    )
    _solid_box(
        'Generator vault ceiling',
        30.0,
        42.9,
        4.8,
        4.8 + CEILING_THICKNESS,
        -38.9,
        -16.1,
        rock,
        solids,
    )
    _wall_x('Generator vault east wall', 42.0, 1, -4.0, 5.2, -38.9, -16.1, rock, solids)
    _wall_z('Generator vault south wall', -17.0, 1, -4.0, 5.2, 29.8, 42.9, rock, solids)
    _wall_z('Generator vault north wall', -38.0, -1, -4.0, 5.2, 29.8, 42.9, rock, solids)
    _wall_x('Generator west south corner', 30.0, -1, -4.0, 5.2, -18.0, -16.8, rock, solids)
    _wall_x('Generator west center wall', 30.0, -1, -4.0, 5.2, -28.0, -24.0, rock, solids)
    # Retaining wall + balcony parapet under Maintenance Control Deck (y = -4.0..-0.8; open above!).
    _solid_box(
        'Generator balcony retaining wall',
        29.65,
        30.0,
        LOWER_Y - FLOOR_THICKNESS,
        -0.8,
        -32.0,
        -28.0,
        rib,
        solids,
    )
    _trim_box('Generator balcony rail', 29.68, 29.97, -0.8, -0.70, -32.0, -28.0, amber)

    # Two towering solid Thermal Core Turbines.
    for label, tz in (('south', -22.9), ('north', -31.1)):
        tx = 36.1
        _solid_box(
            f'Generator turbine {label}',
            tx - 1.1,
            tx + 1.1,
            LOWER_Y,
            4.8,
            tz - 1.1,
            tz + 1.1,
            rib,
            solids,
        )
        _trim_box(
            f'Generator turbine base {label}',
            tx - 1.28,
            tx + 1.28,
            LOWER_Y,
            LOWER_Y + 0.45,
            tz - 1.28,
            tz + 1.28,
            rock,
        )
        for ring_idx, ry in enumerate((-2.0, -0.6, 0.8, 2.2, 3.6), start=1):
            _trim_box(
                f'Generator turbine ring {label} {ring_idx}',
                tx - 1.16,
                tx + 1.16,
                ry - 0.10,
                ry + 0.10,
                tz - 1.16,
                tz + 1.16,
                amber if ring_idx % 2 else etched,
            )
        for fin_idx, (ox, oz) in enumerate(
            ((-1.14, 0.0), (1.14, 0.0), (0.0, -1.14), (0.0, 1.14)), start=1
        ):
            sx, sz = (0.14, 0.36) if ox != 0 else (0.36, 0.14)
            _trim_box(
                f'Generator turbine fin {label} {fin_idx}',
                tx + ox - sx * 0.5,
                tx + ox + sx * 0.5,
                LOWER_Y + 0.45,
                4.5,
                tz + oz - sz * 0.5,
                tz + oz + sz * 0.5,
                etched,
            )

    # Damaged Conduit Bay on East wall of Generator Vault.
    _build_damaged_conduit(42.0, -27.0, LOWER_Y, rib, etched, floor)
    for idx, cz in enumerate((-29.0, -28.0, -26.0, -25.0), start=1):
        _trim_box(
            f'Generator conduit clamp {idx}',
            41.68,
            41.80,
            LOWER_Y + 1.40,
            LOWER_Y + 1.70,
            cz - 0.06,
            cz + 0.06,
            etched,
        )
    for idx, gz in enumerate((-20.5, -27.0, -34.0), start=1):
        _trim_box(
            f'Generator floor grate {idx}',
            30.6,
            41.4,
            LOWER_Y,
            LOWER_Y + 0.014,
            gz - 0.16,
            gz + 0.16,
            etched,
        )
    for idx, rx in enumerate((32.5, 36.1, 39.6), start=1):
        _trim_box(
            f'Generator ceiling rib {idx}', rx - 0.22, rx + 0.22, 4.25, 4.8, -38.0, -17.0, rib
        )

    # 4D. North-East Ascent Ramp (x = 24.0..30.0, z = -38.0..-32.35, y = -3.4 -> -1.8).
    _build_ramp_x(
        'North ascent ramp',
        -38.0,
        -32.35,
        30.0,
        LOWER_Y,
        24.0,
        MAIN_Y,
        LOWER_Y - FLOOR_THICKNESS,
        floor,
        solids,
    )
    # Retaining parapet cleanly separating ramp (z < -32.35) from balcony (z > -32.0).
    _solid_box(
        'North ascent guard wall',
        24.0,
        30.0,
        LOWER_Y - FLOOR_THICKNESS,
        -0.8,
        -32.35,
        -32.0,
        rib,
        solids,
    )
    _trim_box('North ascent guard rail', 24.0, 29.97, -0.8, -0.70, -32.32, -32.03, amber)
    north_slope = (MAIN_Y - LOWER_Y) / (24.0 - 30.0)
    for side_label, gz in (('south', -32.9), ('north', -37.45)):
        for idx in range(5):
            frac = (idx + 0.5) / 5.0
            rx = 30.0 - frac * 6.0
            ry = LOWER_Y + (rx - 30.0) * north_slope + 0.014
            bar = box(
                f'{TRIM_PREFIX}North ramp guide {side_label} {idx}',
                (rx, -gz, ry),
                (0.50, 0.14, 0.018),
                amber,
            )
            bar.rotation_euler.y = -math.atan(north_slope)

    # 4E. Maintenance Control Deck (y = -1.8, ceiling y = 4.8).
    _solid_box(
        'Maintenance deck floor',
        19.0,
        24.0,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -38.25,
        -27.75,
        floor,
        solids,
    )
    _solid_box(
        'Maintenance balcony floor',
        24.0,
        29.65,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -32.0,
        -27.75,
        floor,
        solids,
    )
    _solid_box(
        'Maintenance deck ceiling',
        18.1,
        30.0,
        4.8,
        4.8 + CEILING_THICKNESS,
        -38.9,
        -27.1,
        rock,
        solids,
    )
    _wall_z('Maintenance north wall', -38.0, -1, -2.4, 5.2, 18.1, 30.0, rock, solids)
    _wall_z('Maintenance south wall', -28.0, 1, -2.4, 5.2, 18.1, 30.2, rock, solids)
    _wall_x('Maintenance west-north wall', 19.0, -1, -2.4, 5.2, -38.2, -32.2, rock, solids)
    _solid_box('Maintenance return header', 18.1, 19.0, 4.4, 5.5, -32.4, -28.0, rock, solids)

    # Switch Plinth centered at (29.35, -30.0) facing west (SWITCH_LOCAL = (28.9, -1.8, -30.0)).
    _solid_box(
        'Switch plinth',
        29.05,
        29.65,
        MAIN_Y,
        MAIN_Y + 0.96,
        -30.5,
        -29.5,
        rib,
        solids,
    )
    _trim_box(
        'Switch housing inlay', 28.99, 29.05, MAIN_Y + 0.60, MAIN_Y + 0.80, -30.22, -29.78, amber
    )

    # Maintenance Log Console at (20.2, -33.8).
    _solid_box(
        'Maintenance log console',
        19.8,
        20.6,
        MAIN_Y,
        MAIN_Y + 0.88,
        -34.2,
        -33.4,
        rib,
        solids,
    )
    maint_slate = box(
        f'{TRIM_PREFIX}Maintenance log slate',
        (20.2, 33.8, MAIN_Y + 0.94),
        (0.42, 0.36, 0.06),
        amber,
    )
    maint_slate.rotation_euler.y = -0.22

    # Industrial console bank along north-west wall (leaving NW pickup corner clear).
    _solid_box(
        'Maintenance console bank',
        23.0,
        25.8,
        MAIN_Y,
        MAIN_Y + 1.15,
        -37.9,
        -37.1,
        rib,
        solids,
    )
    for idx, ix in enumerate((23.6, 24.4, 25.2), start=1):
        _trim_box(
            f'Maintenance console pip {idx}',
            ix - 0.14,
            ix + 0.14,
            MAIN_Y + 0.84,
            MAIN_Y + 0.96,
            -37.10,
            -37.04,
            amber,
        )

    # 4F. North Service Return Corridor (y = -1.8, ceiling y = 4.4).
    _solid_box(
        'Service return floor',
        11.0,
        19.0,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -32.45,
        -27.95,
        floor,
        solids,
    )
    _solid_box(
        'Service return ceiling',
        11.0,
        19.0,
        4.4,
        4.4 + CEILING_THICKNESS,
        -33.1,
        -27.3,
        rock,
        solids,
    )
    _wall_z('Service return south wall', -28.2, 1, -2.4, 4.8, 11.0, 19.0, rock, solids)
    _wall_z('Service return north wall', -32.2, -1, -2.4, 4.8, 11.0, 19.0, rock, solids)
    # Gate guide rails and amber lights flanking SERVICE_GATE_LOCAL (14.5, 0.05, -30.2).
    for side_label, gz in (('north', -32.1), ('south', -28.3)):
        _trim_box(
            f'Service gate rail {side_label}',
            14.26,
            14.74,
            MAIN_Y,
            4.4,
            gz - 0.08,
            gz + 0.08,
            rib,
        )
        for face_idx, fx in enumerate((14.12, 14.88), start=1):
            _trim_box(
                f'Service gate light {side_label} {face_idx}',
                fx - 0.06,
                fx + 0.06,
                MAIN_Y + 0.55,
                MAIN_Y + 3.45,
                gz - 0.09,
                gz + 0.09,
                amber,
            )
    _trim_box('Service gate header', 14.24, 14.76, 1.9, 4.4, -32.2, -28.2, rib)
    _trim_box('Service return guide', 11.0, 28.9, MAIN_Y, MAIN_Y + 0.018, -30.28, -30.12, amber)


def _build_west_wing(mats, solids):
    """Zone 5: Survey Crew Quarters, Fractured Ice Breach, and Archive Observation Alcove."""
    rock, floor, rib, etched, amber, cyan, ice, spore, hollow = mats

    # 5A. Survey Crew Quarters (y = -1.8, ceiling y = 3.2).
    _solid_box(
        'Crew quarters floor',
        -25.25,
        -11.0,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -29.0,
        -16.75,
        floor,
        solids,
    )
    _solid_box(
        'Crew quarters ceiling',
        -25.9,
        -11.0,
        3.2,
        3.2 + CEILING_THICKNESS,
        -29.9,
        -16.1,
        rock,
        solids,
    )
    _wall_z('Crew quarters south wall', -17.0, 1, -2.4, 3.8, -25.9, -10.8, rock, solids)
    _wall_x('Crew quarters west wall', -25.0, -1, -2.4, 3.8, -29.9, -16.1, rock, solids)
    _wall_z('Crew quarters north-west shoulder', -29.0, -1, -2.4, 3.8, -25.9, -23.0, rock, solids)
    _wall_z('Crew quarters north-east shoulder', -29.0, -1, -2.4, 3.8, -17.0, -10.8, rock, solids)

    # Four crew bunk berths tucked along south wall.
    for idx, bx in enumerate((-22.5, -19.5, -16.5, -13.5), start=1):
        _solid_box(
            f'Crew bunk {idx}',
            bx - 1.05,
            bx + 1.05,
            MAIN_Y,
            MAIN_Y + 0.48,
            -18.4,
            -17.05,
            rib,
            solids,
        )
        _trim_box(
            f'Crew bunk lamp {idx}',
            bx - 0.30,
            bx + 0.30,
            MAIN_Y + 1.38,
            MAIN_Y + 1.48,
            -17.12,
            -17.02,
            amber,
        )
        _trim_box(
            f'Crew bunk fin {idx}',
            bx + 1.05,
            bx + 1.15,
            MAIN_Y,
            MAIN_Y + 1.15,
            -18.42,
            -17.05,
            etched,
        )

    # Central Survey Planning Table.
    _solid_box(
        'Survey table',
        -19.5,
        -16.5,
        MAIN_Y,
        MAIN_Y + 0.95,
        -24.2,
        -22.4,
        rib,
        solids,
    )
    _trim_box(
        'Survey table map inlay',
        -19.25,
        -16.75,
        MAIN_Y + 0.95,
        MAIN_Y + 0.98,
        -23.95,
        -22.65,
        cyan,
    )
    # Visual Watch Ledger tablet at east edge (-16.1, -0.85, -23.3), clear of table collider.
    _trim_box(
        'Watch ledger pedestal',
        -16.32,
        -15.88,
        MAIN_Y,
        MAIN_Y + 0.88,
        -23.52,
        -23.08,
        rib,
    )
    ledger = box(
        f'{TRIM_PREFIX}Watch ledger', (-16.1, 23.3, MAIN_Y + 0.94), (0.38, 0.32, 0.06), amber
    )
    ledger.rotation_euler.y = 0.18

    # Storage lockers along west wall (keeping (-23.2, -27.5) pickup spot clear).
    for idx, lz in enumerate((-21.5, -24.2), start=1):
        _solid_box(
            f'Crew locker {idx}',
            -25.0,
            -24.25,
            MAIN_Y,
            MAIN_Y + 1.95,
            lz - 0.85,
            lz + 0.85,
            rib,
            solids,
        )

    # 5B. Fractured Ice Breach Cavern (y = -1.8, ceiling y = 5.4).
    _solid_box(
        'Ice breach floor',
        -28.25,
        -16.0,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -46.25,
        -29.0,
        floor,
        solids,
    )
    _solid_box(
        'Ice breach ceiling',
        -28.9,
        -15.8,
        5.4,
        5.4 + CEILING_THICKNESS,
        -46.9,
        -29.0,
        rock,
        solids,
    )
    _wall_z('Ice breach fascia', -29.0, 1, 3.2, 6.1, -25.9, -15.8, rock, solids)
    _wall_z('Ice breach south-west shoulder', -29.0, 1, -2.4, 6.1, -28.9, -23.0, rock, solids)
    _wall_z('Ice breach south-east shoulder', -29.0, 1, -2.4, 6.1, -17.0, -15.8, rock, solids)
    _wall_x('Ice breach west wall', -28.0, -1, -2.4, 6.1, -46.9, -28.8, rock, solids)
    _wall_z('Ice breach north wall', -46.0, -1, -2.4, 6.1, -28.9, -15.8, rock, solids)
    _wall_x('Ice breach east-south wall', -16.0, 1, -2.4, 6.1, -41.5, -28.8, rock, solids)
    _solid_box('Observation alcove header', -16.0, -15.1, 3.2, 6.1, -46.2, -41.3, rock, solids)

    # Two solid Fractured Ice Cover Pillars with angled crystal facets.
    for label, x0, x1, z0, z1 in (
        ('south', -24.5, -22.5, -35.8, -33.8),
        ('north', -19.5, -17.7, -39.8, -38.0),
    ):
        _solid_box(f'Breach ice pillar {label}', x0, x1, MAIN_Y, 2.8, z0, z1, rock, solids)
        cx, cz = (x0 + x1) * 0.5, (z0 + z1) * 0.5
        for sub_idx, (ox, oz, sy, rad, height, rx, ry) in enumerate(
            (
                (0.0, 0.0, 3.3, 0.72, 1.4, 0.14, -0.18),
                (-0.62, 0.55, MAIN_Y + 0.95, 0.42, 2.1, -0.18, 0.22),
                (0.58, -0.52, MAIN_Y + 1.25, 0.36, 2.4, 0.20, -0.25),
            ),
            start=1,
        ):
            shard = cone(
                f'{TRIM_PREFIX}Breach pillar shard {label} {sub_idx}',
                (cx + ox, -(cz + oz), sy),
                rad,
                height,
                ice,
            )
            shard.rotation_euler = (rx, ry, 0.35 * sub_idx)

    # Buckled breach frame beams and glacial crystal clusters.
    for idx, (bx, tilt) in enumerate(((-22.8, 0.14), (-17.2, -0.12)), start=1):
        beam = box(
            f'{TRIM_PREFIX}Breach buckled beam {idx}',
            (bx, 29.0, 1.0),
            (0.28, 0.28, 4.8),
            rib,
        )
        beam.rotation_euler.y = tilt
    for idx, (cx, cz, cy, rad, height, pitch) in enumerate(
        (
            (-27.2, -31.8, MAIN_Y + 0.9, 0.55, 2.2, 0.24),
            (-27.4, -36.5, MAIN_Y + 1.2, 0.65, 2.8, -0.18),
            (-27.3, -40.2, MAIN_Y + 0.8, 0.48, 1.9, 0.30),
            (-26.2, -45.2, MAIN_Y + 1.0, 0.52, 2.1, 0.20),
            (-16.8, -31.5, MAIN_Y + 0.7, 0.42, 1.6, -0.25),
        ),
        start=1,
    ):
        crystal = cone(f'{TRIM_PREFIX}Breach glacier shard {idx}', (cx, -cz, cy), rad, height, ice)
        crystal.rotation_euler.y = pitch

    # Visual-only spore fissure seam in NW corner behind relay_breach_hushcap.
    _trim_box(
        'Breach spore seam recess',
        -27.95,
        -27.60,
        MAIN_Y + 0.05,
        MAIN_Y + 1.95,
        -44.2,
        -41.8,
        hollow,
    )
    for idx, (sx, sy, sz, scale) in enumerate(
        (
            (-27.45, MAIN_Y + 0.35, -42.5, (0.35, 0.55, 0.28)),
            (-27.35, MAIN_Y + 0.95, -43.2, (0.28, 0.48, 0.42)),
            (-27.50, MAIN_Y + 1.45, -42.8, (0.24, 0.36, 0.30)),
            (-27.25, MAIN_Y + 0.22, -43.6, (0.42, 0.40, 0.20)),
        ),
        start=1,
    ):
        ico(f'{TRIM_PREFIX}Breach spore thread {idx}', (sx, -sz, sy), scale, spore, 1)

    # 5C. Archive Observation Alcove (y = -1.8, ceiling y = 3.2).
    _solid_box(
        'Observation alcove floor',
        -16.0,
        -12.4,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -46.25,
        -41.25,
        floor,
        solids,
    )
    _solid_box(
        'Observation alcove ceiling',
        -16.0,
        -12.0,
        3.2,
        3.2 + CEILING_THICKNESS,
        -46.9,
        -40.6,
        rock,
        solids,
    )
    _wall_z('Observation alcove south wall', -41.5, 1, -2.4, 3.8, -16.0, -12.0, rock, solids)
    _wall_z('Observation alcove north wall', -46.0, -1, -2.4, 3.8, -16.0, -12.0, rock, solids)

    # Archive Observation Window bay shared with Grand Archive Vault west wall (x = -12.4..-11.5).
    _solid_box('Observation window sill', -12.4, -11.5, -2.4, -0.55, -45.5, -42.5, rock, solids)
    _solid_box('Observation window lintel', -12.4, -11.5, 1.45, 8.0, -45.5, -42.5, rock, solids)
    _trim_box('Observation sill cap', -12.44, -11.46, -0.55, -0.47, -45.5, -42.5, rib)
    _trim_box('Observation lintel cap', -12.44, -11.46, 1.37, 1.45, -45.5, -42.5, rib)
    # Five vertical solid mullions leave 0.30 m gaps (< half player diameter 0.64 m).
    for idx, mz in enumerate((-45.0, -44.5, -44.0, -43.5, -43.0), start=1):
        _solid_box(
            f'Observation mullion {idx}',
            -12.2,
            -11.7,
            -0.55,
            1.45,
            mz - 0.10,
            mz + 0.10,
            rib,
            solids,
        )


def _build_archive_wing(mats, solids):
    """Zone 6: Archive Gate Passage and Grand Archive Vault (y = -1.8, dais y = -1.2)."""
    rock, floor, rib, etched, amber, cyan, ice, spore, hollow = mats

    # 6A. Archive Gate Passage (y = -1.8, ceiling y = 4.8).
    _solid_box(
        'Gate passage floor',
        -2.65,
        2.65,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -41.0,
        -33.0,
        floor,
        solids,
    )
    _solid_box(
        'Gate passage ceiling',
        -3.3,
        3.3,
        4.8,
        4.8 + CEILING_THICKNESS,
        -41.5,
        -32.5,
        rock,
        solids,
    )
    _wall_x('Gate passage west wall', -2.4, -1, -2.4, 5.4, -41.2, -32.8, rock, solids)
    _wall_x('Gate passage east wall', 2.4, 1, -2.4, 5.4, -41.2, -32.8, rock, solids)
    for side in (-1, 1):
        _trim_box(
            f'Gate guide rail {side}',
            side * 2.30 - 0.08,
            side * 2.30 + 0.08,
            MAIN_Y,
            4.8,
            -37.24,
            -36.76,
            rib,
        )
        for z_idx, gz in enumerate((-36.5, -37.5), start=1):
            _trim_box(
                f'Gate guide light {side}-{z_idx}',
                side * 2.18 - 0.05,
                side * 2.18 + 0.05,
                MAIN_Y + 0.55,
                MAIN_Y + 3.45,
                gz - 0.08,
                gz + 0.08,
                cyan,
            )
    _trim_box('Gate header housing', -2.4, 2.4, 1.9, 4.8, -37.5, -36.5, rib)

    # 6B. Grand Archive Vault (y = -1.8, ceiling y = 7.5).
    _solid_box(
        'Archive floor',
        -11.75,
        11.75,
        MAIN_Y - FLOOR_THICKNESS,
        MAIN_Y,
        -65.25,
        -41.0,
        floor,
        solids,
    )
    _solid_box(
        'Archive ceiling',
        -12.4,
        12.4,
        7.5,
        7.5 + CEILING_THICKNESS,
        -65.9,
        -40.6,
        rock,
        solids,
    )
    _wall_z('Archive south-west shoulder', -41.0, 1, -2.4, 8.0, -12.4, -2.4, rock, solids)
    _wall_z('Archive south-east shoulder', -41.0, 1, -2.4, 8.0, 2.4, 12.4, rock, solids)
    _wall_z('Archive north wall', -65.0, -1, -2.4, 8.0, -12.4, 12.4, rock, solids)
    _wall_x('Archive east wall', 11.5, 1, -2.4, 8.0, -65.9, -40.6, rock, solids)
    # West wall leaves the Observation Window bay open at z = -45.5..-42.5.
    _wall_x('Archive west-south corner', -11.5, -1, -2.4, 8.0, -42.5, -40.6, rock, solids)
    _wall_x('Archive west-main wall', -11.5, -1, -2.4, 8.0, -65.9, -45.5, rock, solids)

    # Central Survey Dais (y = -1.2) with watertight front ramp.
    _solid_box('Archive dais', -4.2, 4.2, MAIN_Y, DAIS_Y, -62.5, -55.5, rock, solids)
    _build_ramp_z(
        'Archive dais ramp',
        -2.6,
        2.6,
        -53.0,
        MAIN_Y,
        -55.5,
        DAIS_Y,
        MAIN_Y - FLOOR_THICKNESS,
        floor,
        solids,
    )
    for side, label in ((-1, 'west'), (1, 'east')):
        wx0, wx1 = (-4.2, -2.6) if side < 0 else (2.6, 4.2)
        _solid_box(
            f'Archive dais wing {label}',
            wx0,
            wx1,
            MAIN_Y,
            DAIS_Y,
            -55.5,
            -53.0,
            rock,
            solids,
        )
        _trim_box(
            f'Archive dais wing trim {label}',
            wx0,
            wx1,
            DAIS_Y - 0.04,
            DAIS_Y + 0.02,
            -53.05,
            -52.95,
            cyan,
        )
    _trim_box(
        'Archive dais trim west', -4.24, -4.16, DAIS_Y - 0.05, DAIS_Y + 0.02, -62.5, -55.5, cyan
    )
    _trim_box(
        'Archive dais trim east', 4.16, 4.24, DAIS_Y - 0.05, DAIS_Y + 0.02, -62.5, -55.5, cyan
    )
    _trim_box(
        'Archive dais trim north', -4.2, 4.2, DAIS_Y - 0.05, DAIS_Y + 0.02, -62.54, -62.46, cyan
    )

    # Survey Log Pedestal at (0.0, -1.2, -60.0).
    _solid_box(
        'Survey log pedestal',
        -0.72,
        0.72,
        DAIS_Y,
        DAIS_Y + 1.06,
        -60.48,
        -59.52,
        rib,
        solids,
    )

    # Grand Survey Wall Map on north wall (z = -64.75, y = 1.0..5.2).
    _trim_box('Archive map backdrop', -5.2, 5.2, 1.0, 5.2, -64.86, -64.64, rib)
    _trim_box('Archive map frame top', -5.3, 5.3, 5.14, 5.30, -64.86, -64.58, etched)
    _trim_box('Archive map frame bottom', -5.3, 5.3, 0.90, 1.06, -64.86, -64.58, etched)
    for idx, tx in enumerate((-3.4, -1.7, 0.0, 1.7, 3.4), start=1):
        _trim_box(
            f'Archive map grid v {idx}', tx - 0.025, tx + 0.025, 1.15, 5.05, -64.64, -64.60, etched
        )
    for idx, ty in enumerate((1.9, 2.8, 3.7, 4.5), start=1):
        _trim_box(
            f'Archive map grid h {idx}', -5.0, 5.0, ty - 0.025, ty + 0.025, -64.64, -64.60, etched
        )
    landmarks = [
        (-3.6, 2.2),
        (-2.2, 2.9),
        (-0.8, 3.4),
        (0.7, 3.1),
        (2.1, 3.9),
        (3.6, 4.4),
    ]
    for idx, (lx, ly) in enumerate(landmarks, start=1):
        _trim_box(
            f'Survey route landmark {idx}',
            lx - 0.14,
            lx + 0.14,
            ly - 0.14,
            ly + 0.14,
            -64.62,
            -64.52,
            cyan,
        )
    for idx, ((x0, y0), (x1, y1)) in enumerate(pairwise(landmarks), start=1):
        trace = box(
            f'{TRIM_PREFIX}Survey route trace {idx}',
            ((x0 + x1) * 0.5, 64.58, (y0 + y1) * 0.5),
            (math.hypot(x1 - x0, y1 - y0), 0.05, 0.05),
            cyan,
        )
        trace.rotation_euler.y = -math.atan2(y1 - y0, x1 - x0)
    # Distant dim amber anomaly mark on the southern Flats sector.
    _trim_box('Survey anomaly mark', -1.45, -1.15, 1.55, 1.85, -64.62, -64.50, amber)

    # Six towering Archive Data Monoliths (z = -41.0..-51.75 left clear for Observation sightline).
    for side, side_label in ((-1, 'west'), (1, 'east')):
        mx = side * 8.8
        for idx, mz in enumerate((-52.5, -57.5, -62.5), start=1):
            _solid_box(
                f'Archive monolith {side_label} {idx}',
                mx - 0.55,
                mx + 0.55,
                MAIN_Y,
                1.4,
                mz - 0.75,
                mz + 0.75,
                rib,
                solids,
            )
            inward_x = mx - side * 0.56
            for slit_idx, sy in enumerate(
                (MAIN_Y + 1.1, MAIN_Y + 1.5, MAIN_Y + 1.9, MAIN_Y + 2.3), start=1
            ):
                _trim_box(
                    f'Archive status slit {side_label} {idx}-{slit_idx}',
                    inward_x - 0.03,
                    inward_x + 0.03,
                    sy - 0.04,
                    sy + 0.04,
                    mz - 0.42,
                    mz + 0.42,
                    cyan,
                )

    # Archive Service Console centered at (+3.1, -1.8, -49.2).
    _solid_box(
        'Archive service console',
        2.42,
        3.78,
        MAIN_Y,
        MAIN_Y + 1.38,
        -49.59,
        -48.81,
        rib,
        solids,
    )
    _trim_box(
        'Service console dark panel',
        2.56,
        3.64,
        MAIN_Y + 0.70,
        MAIN_Y + 1.16,
        -48.81,
        -48.76,
        etched,
    )
    for idx, ix in enumerate((2.76, 3.10, 3.44), start=1):
        _trim_box(
            f'Service console indicator {idx}',
            ix - 0.06,
            ix + 0.06,
            MAIN_Y + 0.96,
            MAIN_Y + 1.03,
            -48.76,
            -48.72,
            amber,
        )

    # Breached east geothermal conduit behind relay_archive_hushcap at (5.6, -1.8, -51.5).
    _trim_box('Archive conduit pipe', 8.5, 11.4, MAIN_Y, MAIN_Y + 0.28, -51.6, -51.1, rib)
    cracked = box(
        f'{TRIM_PREFIX}Archive conduit end',
        (8.15, 51.25, MAIN_Y + 0.12),
        (0.75, 0.34, 0.22),
        etched,
    )
    cracked.rotation_euler.z = -0.38
    _trim_box(
        'Archive conduit breach hollow',
        11.05,
        11.48,
        MAIN_Y + 0.04,
        MAIN_Y + 1.35,
        -52.1,
        -50.6,
        hollow,
    )
    for idx, (sx, sy, sz, scale) in enumerate(
        (
            (10.85, MAIN_Y + 0.24, -51.4, (0.55, 0.42, 0.26)),
            (11.02, MAIN_Y + 0.78, -51.0, (0.30, 0.36, 0.44)),
            (10.35, MAIN_Y + 0.14, -51.8, (0.48, 0.32, 0.18)),
        ),
        start=1,
    ):
        ico(f'{TRIM_PREFIX}Archive spore thread {idx}', (sx, -sz, sy), scale, spore, 1)
    shard = cone(f'{TRIM_PREFIX}Archive conduit frost', (9.4, 51.9, MAIN_Y + 0.42), 0.24, 0.95, ice)
    shard.rotation_euler.y = -0.22

    # Calibration Note Lectern at (-10.4, -1.8, -59.0).
    _solid_box(
        'Calibration lectern',
        -10.65,
        -10.15,
        MAIN_Y,
        MAIN_Y + 0.88,
        -59.22,
        -58.78,
        rib,
        solids,
    )
    cal_slate = box(
        f'{TRIM_PREFIX}Calibration slate',
        (-10.4, 59.0, MAIN_Y + 0.94),
        (0.38, 0.32, 0.06),
        cyan,
    )
    cal_slate.rotation_euler.y = 0.22

    # Five vaulted ceiling ribs and cyan floor guide spine.
    for idx, rz in enumerate((-44.0, -49.0, -54.0, -59.0, -63.5), start=1):
        _trim_box(f'Archive ceiling rib {idx}', -11.5, 11.5, 6.9, 7.5, rz - 0.24, rz + 0.24, rib)
    _trim_box('Archive entry trace', -0.10, 0.10, MAIN_Y, MAIN_Y + 0.018, -53.0, -41.0, cyan)


def _add_wall_lamps(mats):
    """Place wall-mounted lamp fixtures across all six zones (names bind lamp dust motes)."""
    _rock, _floor, rib, _etched, amber, cyan, _ice, _spore, _hollow = mats
    placements = [
        # Vestibule & Grand Descent
        (-4.0, 3.2, -2.5, 'x', 1, cyan),
        (4.0, 3.2, -5.0, 'x', -1, cyan),
        # Concourse
        (-11.0, 4.0, -17.5, 'x', 1, cyan),
        (11.0, 3.6, -26.2, 'x', -1, amber),
        (-11.0, 4.0, -29.5, 'x', 1, cyan),
        (11.0, 3.6, -16.2, 'x', -1, amber),
        # East Conduit Corridor
        (17.5, 1.8, -18.0, 'z', -1, amber),
        (22.0, 1.8, -24.0, 'z', 1, amber),
        # Lower Generator Vault
        (42.0, 2.2, -22.5, 'x', -1, amber),
        (42.0, 2.2, -32.5, 'x', -1, amber),
        # Maintenance Control Deck
        (24.0, 2.2, -28.0, 'z', -1, amber),
        (20.5, 2.2, -38.0, 'z', 1, amber),
        # Survey Crew Quarters
        (-14.0, 2.2, -17.0, 'z', -1, amber),
        (-25.0, 2.2, -26.8, 'x', 1, amber),
        # Fractured Ice Breach & Observation Alcove
        (-28.0, 2.6, -34.0, 'x', 1, cyan),
        (-28.0, 2.6, -42.5, 'x', 1, cyan),
        (-14.2, 2.1, -46.0, 'z', 1, cyan),
        # Grand Archive Vault
        (-11.5, 4.4, -49.5, 'x', 1, cyan),
        (11.5, 4.4, -47.0, 'x', -1, cyan),
        (0.0, 5.6, -65.0, 'z', 1, cyan),
    ]
    for x, y, z, axis, sign, tube in placements:
        _lamp(x, y, z, axis, sign, tube, rib)


def build():
    """Build the expanded Old Relay interior and return the set of solid collider names."""
    rock = material('Relay basalt', (0.088, 0.140, 0.182))
    floor = material('Worn slate', (0.125, 0.210, 0.250), metal=0.20)
    rib = material('Old relay alloy', (0.20, 0.31, 0.36), metal=0.52)
    etched = material('Inlaid tracks', (0.13, 0.25, 0.30), metal=0.25)
    amber = material('Maintenance amber', (1.0, 0.41, 0.10), 3.2)
    cyan = material('Archive cyan', (0.15, 0.76, 0.86), 3.3)
    ice = material('Blue cave crystal', (0.13, 0.31, 0.45), 0.16, 0.26)
    spore = material('Spore mycelium', (0.11, 0.42, 0.36), 0.45)
    hollow = material('Breach hollow', (0.020, 0.028, 0.042))

    mats = (rock, floor, rib, etched, amber, cyan, ice, spore, hollow)
    solids = set()

    _build_vestibule_and_ramp(mats, solids)
    _build_concourse(mats, solids)
    _build_east_wing(mats, solids)
    _build_west_wing(mats, solids)
    _build_archive_wing(mats, solids)
    _add_wall_lamps(mats)
    return solids
