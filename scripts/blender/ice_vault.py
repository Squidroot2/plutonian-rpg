"""Build The Ice Vault interior visual and collision geometry.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y). The hollowed-out
Clan supply cache runs north (-Z) from its cut-ice bulkhead entrance:

  1. Entry airlock & sled vestibule (z = +2.8..-4.8, y = 0.0) with a parked
     supply sled and ration packs clear of the arrival landing.
  2. Cut-ice descent ramp (z = -4.8..-8.6, y = 0.0 -> -1.0).
  3. Split storage corridor & crate bay (z = -8.6..-21.5, y = -1.0) divided by
     a central cut-ice structural pier with chest-high alloy crates and lashed
     sled packs for cover on both lanes.
  4. Short ribbed staging archway (z = -21.5..-24.5, y = -1.0).
  5. Inner staging room (z = -24.5..-39.5, y = -1.0) with flanking cut-ice
     pillars, angled alloy crate cover, parked cargo sleds, field stove, and
     a north focus-crystal staging rack.

One monolithic outline forms floor, walls, and roof with zero seams between rooms.
"""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import material
from high_ice import Batch, Outline, fixture, sample_rim, smoothstep
from mathutils import Vector
from mathutils.geometry import delaunay_2d_cdt

SOLID_PREFIX = 'Ice vault solid '
TRIM_PREFIX = 'Ice vault trim '

ENTRY_Y = 0.0
VAULT_Y = -1.0

# Continuous floor outline in Bevy-local (x, z), ordered around every room.
RIM = [
    (-4.2, 2.8),
    (4.2, 2.8),
    (4.2, -4.6),
    (3.6, -8.6),
    (7.6, -10.8),
    (7.8, -19.5),
    (4.4, -21.8),
    (4.4, -24.5),
    (9.4, -26.5),
    (9.6, -37.2),
    (6.2, -39.5),
    (-6.2, -39.5),
    (-9.6, -37.2),
    (-9.4, -26.5),
    (-4.4, -24.5),
    (-4.4, -21.8),
    (-7.8, -19.5),
    (-7.6, -10.8),
    (-3.6, -8.6),
    (-4.2, -4.6),
]

# Worked straight faces: entrance bulkhead, ramp cheeks, and archway walls.
STRAIGHT = {
    (-4.2, 2.8),
    (4.2, 2.8),
    (4.2, -4.6),
    (4.4, -21.8),
    (-4.4, -24.5),
    (-3.6, -8.6),
    (-4.2, -4.6),
}

# Headroom by zone: ((west, east), (north, south), metres).
HEADROOM = [
    ((-4.5, 4.5), (-5.0, 3.0), 4.2),
    ((-4.0, 4.0), (-9.0, -4.5), 4.2),
    ((-8.0, 8.0), (-21.8, -9.0), 4.8),
    ((-4.6, 4.6), (-24.8, -21.5), 4.2),
    ((-9.8, 9.8), (-40.0, -24.5), 6.2),
]

WALK_PATHS = (
    [(0.0, 2.0), (0.0, -9.0), (-4.4, -15.5), (0.0, -22.5), (0.0, -35.5)],
    [(0.0, -9.0), (4.4, -15.5), (0.0, -22.5)],
)


def palette():
    return {
        'ice': material('Vault cut ice', (0.072, 0.128, 0.188), metal=0.20, roughness=0.38),
        'deep ice': material('Vault deep ice', (0.044, 0.078, 0.126), metal=0.16, roughness=0.46),
        'frost': material('Vault rime frost', (0.155, 0.220, 0.280), metal=0.12, roughness=0.78),
        'worn': material('Vault trodden ice', (0.118, 0.166, 0.214), metal=0.24, roughness=0.48),
        'basalt': material('Vault basalt', (0.056, 0.064, 0.084), roughness=0.84),
        'alloy': material('Vault alloy', (0.205, 0.222, 0.245), metal=0.58, roughness=0.42),
        'dark alloy': material(
            'Vault dark alloy', (0.102, 0.114, 0.132), metal=0.50, roughness=0.52
        ),
        'crate': material('Vault crate green', (0.168, 0.206, 0.198), metal=0.36, roughness=0.54),
        'rust': material('Vault ochre plate', (0.255, 0.155, 0.095), metal=0.32, roughness=0.64),
        'hide': material('Vault pack hide', (0.078, 0.064, 0.078), roughness=0.90),
        'canvas': material('Vault ration wrap', (0.210, 0.192, 0.158), roughness=0.92),
        'amber': material('Vault camp amber', (1.0, 0.56, 0.22), emission=3.2),
        'ember': material('Vault stove ember', (1.0, 0.34, 0.12), emission=2.4),
        'violet': material('Vault Clan crystal', (0.56, 0.44, 1.0), emission=3.4),
        'hollow': material('Vault hollow', (0.005, 0.008, 0.015), roughness=1.0),
    }


def floor_y(x, z):
    """Walking height across vestibule, ramp, storage bay, and inner staging room."""
    _ = x
    return ENTRY_Y + (VAULT_Y - ENTRY_Y) * smoothstep(-4.8, -8.6, z)


def headroom(x, z):
    """Distance from floor to ceiling away from the walls, blended across zones."""
    total = weights = 0.0
    for (west, east), (north, south), height in HEADROOM:
        gap = math.hypot(max(west - x, 0.0, x - east), max(north - z, 0.0, z - south))
        weight = 1.0 / (gap * gap + 0.4) ** 2
        total += weight * height
        weights += weight
    return total / weights


def near_paths(x, z):
    best = math.inf
    for path in WALK_PATHS:
        for (ax, az), (bx, bz) in pairwise(path):
            dx, dz = bx - ax, bz - az
            t = min(max(((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz), 0.0), 1.0)
            best = min(best, math.hypot(x - ax - dx * t, z - az - dz * t))
    return best


def _sheet(name, mats, keys, verts, faces, *, upward):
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


def _spread(outline, spacing, margin, rng):
    xs, zs = ([point[axis] for point in outline.points] for axis in (0, 1))
    left, near_z = min(xs), min(zs)
    for col in range(int((max(xs) - left) / spacing) + 1):
        for row in range(int((max(zs) - near_z) / spacing) + 1):
            x = left + (col + rng.uniform(0.2, 0.8)) * spacing
            z = near_z + (row + rng.uniform(0.2, 0.8)) * spacing
            if outline.contains(x, z) and outline.distance(x, z) > margin:
                yield Vector((x, z))


def _fill(outline, points):
    count = len(outline.points)
    edges = [(index, (index + 1) % count) for index in range(count)]
    verts, _, faces, origins, _, _ = delaunay_2d_cdt(points, edges, [], 0, 0.0001)
    if not all(origins):
        raise RuntimeError('The Ice Vault outline crosses itself')
    for face in faces:
        x, z = (sum(verts[index][axis] for index in face) / 3 for axis in (0, 1))
        if outline.contains(x, z):
            yield [origins[index][0] for index in face], x, z


def _build_shell(mats):
    """Build seamless cut-ice floor, faceted ice walls, and vaulted ice ceiling."""
    rng = random.Random(11202)
    outline = Outline(sample_rim(RIM, STRAIGHT, rng))
    rim = outline.points
    count = len(rim)

    # Walkable floor sheet.
    ground = [*rim, *_spread(outline, 1.8, 0.7, rng)]
    floor_faces = []
    for face, x, z in _fill(outline, ground):
        worn = near_paths(x, z) < 1.85
        floor_faces.append((face, 'worn' if worn else rng.choice(['ice', 'ice', 'deep ice'])))
    _sheet(
        f'{SOLID_PREFIX}Ice floor',
        mats,
        ['worn', 'ice', 'deep ice'],
        [(p.x, floor_y(p.x, p.y), p.y) for p in ground],
        floor_faces,
        upward=True,
    )

    # Vaulted cut-ice roof sheet arching up from wall shoulders.
    roof = [*rim, *_spread(outline, 2.0, 0.7, rng)]
    roof_verts = []
    for p in roof:
        inset = smoothstep(0.0, 3.2, outline.distance(p.x, p.y))
        rise = headroom(p.x, p.y) * (0.64 + 0.36 * inset)
        jitter = rng.uniform(-0.14, 0.14) if inset > 0.1 else 0.0
        roof_verts.append((p.x, floor_y(p.x, p.y) + rise + jitter, p.y))
    roof_faces = [
        (face, rng.choice(['ice', 'deep ice', 'deep ice', 'frost']))
        for face, _x, _z in _fill(outline, roof)
    ]
    _sheet(
        f'{SOLID_PREFIX}Ice roof',
        mats,
        ['ice', 'deep ice', 'frost'],
        roof_verts,
        roof_faces,
        upward=False,
    )

    # Faceted cut-ice walls connecting floor rim cleanly to roof rim.
    wall_verts = []
    wall_faces = []
    rings = 4
    for index, point in enumerate(rim):
        base = floor_y(point.x, point.y)
        top = roof_verts[index][1]
        prev_pt = rim[index - 1]
        next_pt = rim[(index + 1) % count]
        inward = Vector((next_pt.y - prev_pt.y, prev_pt.x - next_pt.x)).normalized()
        for ring in range(rings):
            t = ring / (rings - 1)
            # Subtle inward chisel facet on mid-wall bands while keeping floor/roof rims exact.
            bulge = (
                math.sin(math.pi * t) * rng.uniform(-0.16, 0.18) if 0 < ring < rings - 1 else 0.0
            )
            px = point.x + inward.x * bulge
            pz = point.y + inward.y * bulge
            wall_verts.append((px, base + (top - base) * t, pz))
    for i in range(count):
        j = (i + 1) % count
        for r in range(rings - 1):
            a = i * rings + r
            b = j * rings + r
            c = j * rings + r + 1
            d = i * rings + r + 1
            key = 'frost' if r == 0 and (i % 3 == 0) else rng.choice(['ice', 'ice', 'deep ice'])
            wall_faces.append(([a, b, c], key))
            wall_faces.append(([a, c, d], key))
    _sheet(
        f'{SOLID_PREFIX}Ice walls',
        mats,
        ['ice', 'deep ice', 'frost'],
        wall_verts,
        wall_faces,
        upward=None,
    )


def _build_bulkhead(mats):
    """Build the interior south exit bulkhead matching the exterior vault mouth."""
    solids = Batch(
        f'{SOLID_PREFIX}Vault mouth',
        [mats['dark alloy'], mats['alloy'], mats['basalt']],
    )
    trim = Batch(
        f'{TRIM_PREFIX}Vault mouth trim',
        [mats['alloy'], mats['dark alloy'], mats['hollow']],
    )
    mz = 2.65
    for side in (-1, 1):
        solids.box((side * 1.90, 1.75, mz - 0.15), (0.68, 3.60, 0.72), mats['dark alloy'])
        trim.box((side * 1.58, 1.75, mz - 0.50), (0.14, 3.25, 0.10), mats['alloy'])
    solids.box((0.0, 3.55, mz - 0.15), (4.60, 0.72, 0.80), mats['dark alloy'])
    trim.box((0.0, 3.25, mz - 0.54), (4.00, 0.16, 0.12), mats['alloy'])
    trim.box((0.0, 0.04, mz - 0.40), (3.40, 0.08, 0.90), mats['alloy'])
    trim.box((0.0, 1.65, mz + 0.05), (3.20, 3.20, 0.18), mats['hollow'])

    # Exit flank sconces so the way back out reads unmistakably.
    for side in (-1, 1):
        trim.box((side * 2.15, 2.05, mz - 0.52), (0.30, 0.24, 0.30), mats['alloy'])
        fixture(
            'Clan focus shard',
            (side * 2.15, 2.40, mz - 0.52),
            (0.22, 0.40, 0.22),
            mats['violet'],
        )
    solids.finish()
    trim.finish()


def _build_piers_and_ribs(mats):
    """Build the split-bay cut-ice structural pier, staging pillars, and overhead ice ribs."""
    rng = random.Random(11203)
    solids = Batch(
        f'{SOLID_PREFIX}Ice piers',
        [mats['ice'], mats['deep ice'], mats['frost'], mats['dark alloy']],
    )
    trim = Batch(
        f'{TRIM_PREFIX}Archway ribs',
        [mats['ice'], mats['dark alloy'], mats['alloy']],
    )

    # Central cut-ice pier splitting the storage bay into west crate and east sled lanes.
    # Also blocks direct sightlines from the entrance vestibule into the inner staging room.
    solids.block(
        (0.0, VAULT_Y + 2.55, -15.5),
        (2.55, 5.2, 4.10),
        (0.86, 0.88),
        mats['ice'],
    )
    # Riveted alloy bracing collars around the central pier.
    for hy in (0.95, 2.75):
        trim.box((0.0, VAULT_Y + hy, -15.5), (2.62, 0.16, 4.16), mats['dark alloy'])
    for side in (-1, 1):
        solids.stone(
            (side * 1.15, VAULT_Y + 0.45, -17.3),
            (0.95, 0.90, 0.95),
            mats['frost'],
            rng,
        )

    # Twin faceted cut-ice pillars framing the vaulted inner staging room.
    for px, pz in ((-4.6, -32.2), (4.6, -32.2)):
        solids.taper((px, VAULT_Y + 3.2, pz), (2.15, 6.5, 2.15), 0.78, mats['ice'], sides=7)
        solids.taper((px, VAULT_Y + 0.45, pz), (2.45, 0.95, 2.45), 0.88, mats['frost'], sides=7)
        trim.taper((px, VAULT_Y + 2.10, pz), (2.06, 0.16, 2.06), 1.0, mats['dark alloy'], sides=7)

    # Cut-ice & alloy rib brackets framing the ramp entry and staging archway.
    for rz, half_w, top_h in ((-8.6, 3.6, 3.85), (-22.2, 4.3, 3.95), (-24.2, 4.3, 3.95)):
        by = floor_y(0.0, rz)
        for side in (-1, 1):
            trim.box(
                (side * (half_w - 0.18), by + top_h * 0.5, rz),
                (0.38, top_h, 0.44),
                mats['dark alloy'],
            )
        trim.box((0.0, by + top_h - 0.18, rz), (half_w * 2.0, 0.42, 0.48), mats['dark alloy'])
        trim.box((0.0, by + top_h - 0.40, rz), (half_w * 1.85, 0.10, 0.22), mats['alloy'])

    solids.finish()
    trim.finish()


def _add_crate_stack(solids, trim, x, y, z, size, yaw, mats, *, stacked=False):
    """Place a tactical chest-high alloy crate (optionally topped with a smaller supply case)."""
    w, h, d = size
    solids.box((x, y + h * 0.5, z), (w, h, d), mats['crate'], (0.0, 0.0, yaw))
    trim.box((x, y + h + 0.04, z), (w + 0.06, 0.08, d + 0.06), mats['dark alloy'], (0.0, 0.0, yaw))
    trim.box((x, y + h * 0.5, z), (w + 0.04, 0.10, d + 0.04), mats['rust'], (0.0, 0.0, yaw))
    if stacked:
        sw, sh, sd = w * 0.62, 0.44, d * 0.62
        solids.box(
            (x, y + h + 0.08 + sh * 0.5, z),
            (sw, sh, sd),
            mats['dark alloy'],
            (0.0, 0.0, yaw + 0.18),
        )
        trim.box(
            (x, y + h + 0.08 + sh * 0.5, z),
            (sw + 0.04, 0.08, sd + 0.04),
            mats['alloy'],
            (0.0, 0.0, yaw + 0.18),
        )


def _add_pack_pile(solids, trim, x, y, z, yaw, mats):
    """Place lashed frontier ration packs and sled bundles for low cover or wall storage."""
    solids.box((x, y + 0.52, z), (1.35, 1.04, 1.05), mats['hide'], (0.0, 0.0, yaw))
    trim.box((x, y + 1.08, z), (1.05, 0.34, 0.78), mats['canvas'], (0.0, 0.0, yaw - 0.12))
    trim.box((x, y + 0.56, z), (1.40, 0.10, 1.10), mats['rust'], (0.0, 0.0, yaw))


def _add_cargo_sled(solids, trim, x, y, z, yaw, mats):
    """Place an unhitched Clan cargo sled loaded with lashed supply bundles."""
    c, s = math.cos(yaw), math.sin(yaw)

    def pt(lx, ly, lz):
        return (x + c * lx + s * lz, y + ly, z - s * lx + c * lz)

    solids.box(pt(0.0, 0.58, 0.0), (1.42, 1.16, 2.45), mats['dark alloy'], (0.0, 0.0, yaw))
    for side in (-0.60, 0.60):
        trim.box(pt(side, 0.12, 0.0), (0.14, 0.18, 2.72), mats['alloy'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.28, 0.0), (1.42, 0.12, 2.40), mats['alloy'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.78, -0.35), (1.22, 0.80, 1.22), mats['hide'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.68, 0.68), (1.10, 0.64, 0.88), mats['crate'], (0.0, 0.0, yaw))
    for oz in (-0.64, -0.06, 0.68):
        trim.box(pt(0.0, 0.78, oz), (1.28, 0.84, 0.10), mats['rust'], (0.0, 0.0, yaw))


def _build_props_and_lights(mats):
    """Place tactical crate cover, sled packs, cargo sleds, camp lamps, and focus shards."""
    crates_solid = Batch(
        f'{SOLID_PREFIX}Supply crates',
        [mats['crate'], mats['dark alloy'], mats['hide']],
    )
    sleds_solid = Batch(
        f'{SOLID_PREFIX}Cargo sleds',
        [mats['dark alloy'], mats['crate'], mats['hide']],
    )
    racks_solid = Batch(
        f'{SOLID_PREFIX}Staging racks',
        [mats['dark alloy'], mats['alloy'], mats['basalt']],
    )
    trim = Batch(
        f'{TRIM_PREFIX}Supply details',
        [
            mats['alloy'],
            mats['dark alloy'],
            mats['crate'],
            mats['rust'],
            mats['hide'],
            mats['canvas'],
            mats['amber'],
            mats['ember'],
            mats['violet'],
        ],
    )

    # 1. Vestibule: sled parked neatly on west flank, crate & packs on east flank (center clear).
    _add_cargo_sled(sleds_solid, trim, -2.9, ENTRY_Y, -1.5, 0.08, mats)
    _add_crate_stack(
        crates_solid, trim, 3.0, ENTRY_Y, -2.2, (1.25, 1.05, 1.05), -0.16, mats, stacked=True
    )

    # 2. Split storage bay: chest-high alloy crates & sled packs for mid-lane cover
    # while leaving >= 2.5 m walkable aisles on both sides of the central pier.
    _add_crate_stack(crates_solid, trim, -4.6, VAULT_Y, -12.6, (1.45, 1.15, 1.05), 0.18, mats)
    _add_crate_stack(
        crates_solid, trim, -5.2, VAULT_Y, -17.6, (1.30, 1.05, 1.15), -0.24, mats, stacked=True
    )
    _add_pack_pile(crates_solid, trim, 5.4, VAULT_Y, -12.4, -0.22, mats)
    _add_crate_stack(crates_solid, trim, 4.8, VAULT_Y, -18.2, (1.45, 1.15, 1.05), 0.25, mats)

    # 3. Inner staging room: angled chest-high alloy crates for ranged cover against Crystal Bolt
    # and clean flanking lines around the twin ice pillars.
    _add_crate_stack(crates_solid, trim, -2.4, VAULT_Y, -27.2, (1.55, 1.20, 1.05), 0.22, mats)
    _add_crate_stack(
        crates_solid, trim, 2.6, VAULT_Y, -28.8, (1.50, 1.18, 1.05), -0.28, mats, stacked=False
    )
    _add_pack_pile(crates_solid, trim, -7.2, VAULT_Y, -34.2, 0.32, mats)
    _add_cargo_sled(sleds_solid, trim, 7.6, VAULT_Y, -34.4, -0.20, mats)

    # 4. North staging rack & Clan basalt field stove against the back wall (z = -38.2).
    racks_solid.box((0.0, VAULT_Y + 0.52, -38.2), (3.8, 1.04, 1.15), mats['dark alloy'])
    trim.box((0.0, VAULT_Y + 1.08, -38.2), (3.92, 0.08, 1.22), mats['alloy'])
    for side in (-1.4, 0.0, 1.4):
        trim.box((side, VAULT_Y + 1.32, -38.3), (0.28, 0.42, 0.28), mats['alloy'])
        fixture(
            'Clan focus shard',
            (side, VAULT_Y + 1.72, -38.3),
            (0.24, 0.48, 0.24),
            mats['violet'],
        )
    # Warm basalt stove beside the west staging flank.
    racks_solid.taper(
        (-7.6, VAULT_Y + 0.55, -29.2), (1.15, 1.10, 1.15), 0.82, mats['basalt'], sides=8
    )
    trim.box((-7.05, VAULT_Y + 0.55, -29.2), (0.14, 0.36, 0.42), mats['ember'])

    # Clan camp lamp standards (using 'Trapper camp lamp' fixture hook for restrained amber fill).
    for lx, lz in ((-2.8, -4.2), (2.6, -15.5), (-3.0, -24.0), (5.8, -31.8)):
        ly = floor_y(lx, lz)
        racks_solid.box((lx, ly + 1.10, lz), (0.24, 2.20, 0.24), mats['dark alloy'])
        trim.box((lx, ly + 2.24, lz), (0.44, 0.10, 0.44), mats['alloy'])
        fixture('Trapper camp lamp', (lx, ly + 2.04, lz), (0.28, 0.30, 0.28), mats['amber'])

    crates_solid.finish()
    sleds_solid.finish()
    racks_solid.finish()
    trim.finish()


def build():
    mats = palette()
    _build_shell(mats)
    _build_bulkhead(mats)
    _build_piers_and_ribs(mats)
    _build_props_and_lights(mats)
    return {obj.name for obj in bpy.context.scene.objects if obj.name.startswith(SOLID_PREFIX)}
