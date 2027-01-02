"""Build the northeast shelf spur breaking out past Nivalis to the Ice Vault entrance.

All authored coordinates are Bevy (x, y, z) where north is -Z and east is +X;
Blender maps Bevy (x, y, z) to (x, -z, y).

The spur opens through a cut-ice breach in the northeast shelf escarpment
between (22, -130.75) and (34, -130.72), curving gently north-northeast into a
sheltered cut-ice forecourt tucked out of sight of Nivalis's watch and clear of
the Beacon Trail's western massifs.
"""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import material
from beacon_trail import shelf_y
from high_ice import Batch, IceField, fixture, nearest_on, smoothstep

SOLID_PREFIX = 'Ice vault spur solid '
TRIM_PREFIX = 'Ice vault spur trim '

OPEN_SEAM_Z = -131.2
FORECOURT_Y = 2.20

# Transition anchor and return landing in Nivalis Basin local Bevy coords.
ENTRANCE_MOUTH_BEVY = (46.0, FORECOURT_Y, -170.0)
RETURN_LANDING_BEVY = (46.0, FORECOURT_Y + 3.0, -166.0)

# Walkable centerline from the shelf breach to the sheltered vault forecourt: Bevy (x, z, y).
SPUR_PATH = (
    (28.0, OPEN_SEAM_Z, 0.98),
    (32.0, -142.0, 1.45),
    (40.5, -153.5, 1.95),
    (46.0, -163.5, FORECOURT_Y),
    (46.0, -171.5, FORECOURT_Y),
)

# Walkable rim of the northeast spur in Bevy (x, z), ordered counter-clockwise.
# The closing edge (21.5, OPEN_SEAM_Z) -> (34.5, OPEN_SEAM_Z) stays open onto the Ice shelf.
RIM = (
    (34.5, OPEN_SEAM_Z),
    (38.5, -141.0),
    (48.5, -151.0),
    (55.5, -158.0),
    (56.0, -169.5),
    (51.5, -174.0),
    (40.5, -174.0),
    (35.5, -168.5),
    (35.5, -158.0),
    (29.0, -148.0),
    (23.0, -139.0),
    (21.5, OPEN_SEAM_Z),
)
OPEN_EDGES = {(21.5, OPEN_SEAM_Z)}

# Broad ice shoulders framing the spur while staying well clear of the Beacon Trail (x >= 75).
MASSIFS = (
    (11.0, -149.0, 14.0, 17.0),
    (23.0, -172.0, 15.0, 20.0),
    (46.0, -190.0, 18.0, 22.0),
    (66.0, -168.0, 14.0, 18.0),
    (56.0, -142.0, 13.0, 16.0),
)

# Blender (x, y, z) relocations for shelf escarpments that previously plugged the NE breach lane.
# Keeps beacon_trail.ESCARPMENT_MOVES untouched.
ESCARPMENT_MOVES = {
    'Ice escarpment.008': (38.0, 104.5, 1.20),
    'Ice escarpment.010': (11.5, 115.5, 1.20),
    'Ice escarpment.018': (40.5, 119.5, 1.20),
}


def is_ice_vault_spur(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_ice_vault_spur(obj.name) or obj.name.startswith('Clan focus shard'):
            if obj.name.startswith('Clan focus shard') and obj.location.y < 125.0:
                continue
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)


def reposition_escarpments():
    for name, location in ESCARPMENT_MOVES.items():
        obj = bpy.data.objects.get(name)
        if obj is not None:
            obj.location = location


def trail_distance(x, z):
    return nearest_on(SPUR_PATH, x, z)[0]


def ground(x, z):
    """Walking height along the northeast spur and level forecourt before the vault mouth."""
    total = weights = 0.0
    for pair in pairwise(SPUR_PATH):
        distance, height = nearest_on(pair, x, z)
        weight = 1.0 / (distance * distance + 3.5) ** 2
        total += weight * height
        weights += weight
    height = total / weights

    # Keep the sheltered vault forecourt level so the entrance threshold and return landing sit flat.
    court = math.hypot(max(abs(x - 46.0) - 7.5, 0.0), max(-174.0 - z, z - (-159.0), 0.0))
    height += (FORECOURT_Y - height) * (1.0 - smoothstep(0.0, 6.0, court))

    # Match the inclined Ice shelf seamlessly across the breach mouth (8 mm tuck prevents z-fighting).
    join = smoothstep(OPEN_SEAM_Z, -135.5, z)
    under = 0.008 * (1.0 - smoothstep(OPEN_SEAM_Z, -130.9, z))
    base = shelf_y(z) - under
    return base + (height - base) * join


def allow_outside(x, z):
    """Keep the breach throat open and stay off the main Ice shelf and Beacon Trail."""
    if z > OPEN_SEAM_Z and 21.3 < x < 34.7:
        return False
    return z < -130.2 and x < 72.0


def palette():
    return {
        'ice': material('Vault spur ice', (0.068, 0.118, 0.172), metal=0.22, roughness=0.40),
        'shadow ice': material('Vault spur shadow ice', (0.038, 0.058, 0.092), roughness=0.62),
        'frost': material(
            'Vault spur rime frost', (0.148, 0.212, 0.272), metal=0.14, roughness=0.80
        ),
        'trail': material(
            'Vault spur sled track', (0.118, 0.180, 0.236), metal=0.26, roughness=0.42
        ),
        'basalt': material('Vault spur basalt', (0.044, 0.056, 0.082), roughness=0.84),
        'alloy': material('Vault spur alloy', (0.185, 0.205, 0.228), metal=0.58, roughness=0.44),
        'dark alloy': material(
            'Vault spur dark alloy', (0.095, 0.106, 0.122), metal=0.52, roughness=0.52
        ),
        'crate': material('Vault spur crate', (0.165, 0.195, 0.190), metal=0.38, roughness=0.56),
        'hide': material('Vault spur pack wrap', (0.072, 0.060, 0.074), roughness=0.90),
        'strap': material('Vault spur strap', (0.255, 0.160, 0.095), roughness=0.72),
        'violet': material('Vault spur Clan crystal', (0.56, 0.44, 1.0), emission=3.4),
        'hollow': material('Vault spur hollow', (0.005, 0.008, 0.015), roughness=1.0),
    }


def _add_marker_post(solids, trim, x, z, yaw, mats):
    """Place a weathered Clan trail post holding a cold-violet focus shard."""
    y = ground(x, z)
    c, s = math.cos(yaw), math.sin(yaw)
    solids.block(
        (x, y + 0.95, z), (0.42, 2.05, 0.42), (0.72, 0.72), mats['dark alloy'], (0.0, 0.0, yaw)
    )
    trim.box((x, y + 1.65, z), (0.54, 0.14, 0.54), mats['alloy'], (0.0, 0.0, yaw))
    trim.box(
        (x + c * 0.26, y + 1.88, z - s * 0.26), (0.12, 0.42, 0.12), mats['alloy'], (0.0, 0.0, yaw)
    )
    fixture('Clan focus shard', (x, y + 2.18, z), (0.26, 0.48, 0.26), mats['violet'])


def _add_crate(solids, trim, x, y, z, size, yaw, mats):
    """Place one riveted Clan alloy supply crate on flat forecourt ice."""
    w, h, d = size
    solids.box((x, y + h * 0.5, z), (w, h, d), mats['crate'], (0.0, 0.0, yaw))
    trim.box((x, y + h + 0.04, z), (w + 0.06, 0.08, d + 0.06), mats['dark alloy'], (0.0, 0.0, yaw))
    trim.box((x, y + h * 0.5, z), (w + 0.04, 0.10, d + 0.04), mats['strap'], (0.0, 0.0, yaw))


def _add_sled(solids, trim, x, y, z, yaw, mats):
    """Place a parked frontier cargo sled loaded with lashed supply packs."""
    c, s = math.cos(yaw), math.sin(yaw)

    def pt(lx, ly, lz):
        return (x + c * lx + s * lz, y + ly, z - s * lx + c * lz)

    # Solid bounding deck + pack cargo so collision stays clean and generous.
    solids.box(pt(0.0, 0.55, 0.0), (1.35, 1.10, 2.35), mats['dark alloy'], (0.0, 0.0, yaw))
    for side in (-0.58, 0.58):
        trim.box(pt(side, 0.12, 0.0), (0.14, 0.18, 2.60), mats['alloy'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.28, 0.0), (1.36, 0.12, 2.30), mats['alloy'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.72, -0.35), (1.16, 0.76, 1.15), mats['hide'], (0.0, 0.0, yaw))
    trim.box(pt(0.0, 0.64, 0.65), (1.06, 0.60, 0.85), mats['crate'], (0.0, 0.0, yaw))
    for oz in (-0.60, -0.10, 0.65):
        trim.box(pt(0.0, 0.74, oz), (1.22, 0.80, 0.10), mats['strap'], (0.0, 0.0, yaw))


def _build_vault_entrance(mats):
    """Build the sheltered cut-ice vault headwall, alloy bulkhead, and forecourt Clan gear."""
    rng = random.Random(1120)
    solid_mats = [
        mats['ice'],
        mats['shadow ice'],
        mats['frost'],
        mats['basalt'],
        mats['alloy'],
        mats['dark alloy'],
        mats['crate'],
    ]
    trim_mats = [
        mats['ice'],
        mats['frost'],
        mats['alloy'],
        mats['dark alloy'],
        mats['crate'],
        mats['hide'],
        mats['strap'],
        mats['hollow'],
    ]
    solids = Batch(f'{SOLID_PREFIX}vault mouth', solid_mats)
    trim = Batch(f'{TRIM_PREFIX}vault details', trim_mats)

    # Plug breach cheeks cleanly into Shelf cliffs so no seam shows at the rim.
    for cx, cz, tilt in (
        (20.6, -130.9, (0.12, 0.08, 0.24)),
        (35.4, -130.9, (-0.10, -0.06, -0.22)),
    ):
        cy = shelf_y(cz)
        solids.block((cx, cy + 4.4, cz), (5.6, 10.2, 5.2), (0.36, 0.42), mats['basalt'], tilt)

    # Flanking cut-ice buttresses and overhanging brow at the north end of the forecourt.
    mx, my, mz = 46.0, FORECOURT_Y, -172.0
    for side in (-1, 1):
        solids.block(
            (mx + side * 4.4, my + 3.4, mz - 0.8),
            (4.8, 8.2, 5.2),
            (0.48, 0.56),
            mats['ice'] if side < 0 else mats['shadow ice'],
            (0.08, -side * 0.14, side * 0.18),
        )
        # Cut-ice cheek faces stepping inward to frame the bulkhead.
        solids.box(
            (mx + side * 2.55, my + 2.1, mz + 0.1),
            (1.6, 4.6, 2.2),
            mats['shadow ice'],
        )
    # Sloped cut-ice overhang canopy sheltering the doorway from above.
    solids.block(
        (mx, my + 4.6, mz - 0.4),
        (10.8, 2.4, 5.4),
        (0.84, 0.78),
        mats['ice'],
        (0.10, 0.0, 0.0),
    )

    # Riveted Clan alloy vault bulkhead around the doorway (3.2 m wide x 3.1 m tall clear opening).
    for side in (-1, 1):
        solids.box(
            (mx + side * 1.92, my + 1.70, mz + 0.65),
            (0.64, 3.50, 1.35),
            mats['dark alloy'],
        )
        trim.box(
            (mx + side * 1.62, my + 1.70, mz + 1.34),
            (0.14, 3.20, 0.12),
            mats['alloy'],
        )
    solids.box((mx, my + 3.55, mz + 0.65), (4.70, 0.78, 1.55), mats['dark alloy'])
    trim.box((mx, my + 3.24, mz + 1.44), (4.10, 0.18, 0.14), mats['alloy'])
    # Low alloy threshold sill flush with the forecourt ice.
    trim.box((mx, my + 0.04, mz + 1.05), (3.60, 0.08, 1.15), mats['alloy'])
    # Solid dark backplug behind the vault throat so nothing can clip past the entrance.
    solids.box((mx, my + 1.80, mz - 0.65), (4.0, 3.80, 1.10), mats['basalt'])
    trim.box((mx, my + 1.65, mz + 0.05), (3.30, 3.20, 0.25), mats['hollow'])

    # Cold-violet Clan focus shards flanking the bulkhead and marking the spur turnoff.
    for side in (-1, 1):
        trim.box((mx + side * 2.18, my + 2.15, mz + 1.38), (0.34, 0.26, 0.34), mats['alloy'])
        fixture(
            'Clan focus shard',
            (mx + side * 2.18, my + 2.52, mz + 1.38),
            (0.24, 0.44, 0.24),
            mats['violet'],
        )

    # Wayfinding Clan marker posts off the north shelf and along the spur bend.
    _add_marker_post(solids, trim, 25.0, -133.5, 0.35, mats)
    _add_marker_post(solids, trim, 37.8, -148.5, -0.45, mats)

    # Sheltered sled and alloy supply crates tucked along the forecourt flanks,
    # well clear of the entrance mouth (46, -170) and return landing (46, -166).
    _add_sled(solids, trim, 39.2, my, -165.0, 0.28, mats)
    _add_crate(solids, trim, 51.6, my, -166.5, (1.40, 1.10, 1.05), -0.22, mats)
    _add_crate(solids, trim, 52.2, my, -164.8, (1.05, 0.85, 0.95), 0.14, mats)
    _add_crate(solids, trim, 39.4, my, -161.2, (1.20, 0.95, 1.00), 0.40, mats)

    # Subtle frost drift stones tucking the bulkhead feet into the cliff walls.
    for dx, dz, scale in ((-4.2, 1.4, 1.2), (4.4, 1.2, 1.3), (-5.8, 3.8, 1.1), (6.0, 3.5, 1.2)):
        solids.stone(
            (mx + dx, my + 0.35, mz + dz),
            (scale * 1.4, scale * 0.85, scale * 1.2),
            mats['frost'],
            rng,
        )

    solids.finish()
    trim.finish()


def build():
    clear()
    mats = palette()
    IceField(
        solid_name=f'{SOLID_PREFIX}High ice',
        far_name=f'{TRIM_PREFIX}Far ice',
        rim=RIM,
        straight=(),
        massifs=MASSIFS,
        bounds=(4.0, 74.0, -206.0, -129.0),
        seed=11201,
        ground=ground,
        trail_distance=trail_distance,
        wall=lambda _x, _z: 4.4,
        open_edges=OPEN_EDGES,
        allow_outside=allow_outside,
    ).build(mats)
    _build_vault_entrance(mats)
