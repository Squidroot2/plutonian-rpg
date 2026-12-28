"""Procedural Blender art for the backgrounds roster armor and headgear.

Pieces across four weight classes, authored in Pluto's constructed-gear
vocabulary (glacier ceramic slabs, salvaged Relay alloy, woven basalt fibre,
fired stone, and restrained amber/cyan accents) rather than medieval Earth forms.
"""

import math

from asset_helpers import box, cone, material
from background_gear import solid_mesh
from musket import chamfered_plate
from scatter_pistol import crystal_materials, sliver

HEAVY_ARMOR = 'heavy_armor'
HEAVY_HELMET = 'heavy_helmet'
MINING_GEAR = 'mining_gear'
MINER_HELMET = 'miner_helmet'
GUARD_ARMOR = 'guard_armor'
GUARD_HELMET = 'guard_helmet'
COMMON_CLOTHES = 'common_clothes'
EXPLORER_HAT = 'explorer_hat'
ROBES = 'robes'
FINE_CLOTHES = 'fine_clothes'

CLAN_CASTER_ROBES = 'clan_caster_robes'
CLAN_HUNTER_ARMOR = 'clan_hunter_armor'
CLAN = (CLAN_CASTER_ROBES, CLAN_HUNTER_ARMOR)

BONES = {
    CLAN_CASTER_ROBES: 'spine',
    CLAN_HUNTER_ARMOR: 'spine',
    HEAVY_ARMOR: 'spine',
    HEAVY_HELMET: 'head',
    MINING_GEAR: 'spine',
    MINER_HELMET: 'head',
    GUARD_ARMOR: 'spine',
    GUARD_HELMET: 'head',
    COMMON_CLOTHES: 'spine',
    EXPLORER_HAT: 'head',
    ROBES: 'spine',
    FINE_CLOTHES: 'spine',
}

NAMES = tuple(BONES.keys())

# Every body garment, mounted on the spine: the player's field and reinforced
# armour plus the background pieces above. This is the one list the marking
# fits and the body-build clearance check both derive from.
BODY_GARMENTS = (
    'field_armor',
    'reinforced_armor',
    *(name for name, bone in BONES.items() if bone == 'spine'),
)


def frustum_shell(
    name,
    z_bottom,
    z_top,
    rx_bottom,
    ry_bottom,
    rx_top,
    ry_top,
    mat,
    segments=12,
    offset_y=0.0,
    *,
    slope=0.0,
):
    """Build a closed faceted elliptical frustum shell wrapping the Plutonian mantle."""
    vertices = []
    for z, rx, ry in [(z_bottom, rx_bottom, ry_bottom), (z_top, rx_top, ry_top)]:
        for idx in range(segments):
            angle = 2 * math.pi * idx / segments + math.pi / segments
            x = rx * math.cos(angle)
            vertices.append((x, offset_y + ry * math.sin(angle), z + slope * x))
    bottom_cap = len(vertices)
    vertices.append((0.0, offset_y, z_bottom))
    top_cap = len(vertices)
    vertices.append((0.0, offset_y, z_top))
    faces = []
    for idx in range(segments):
        nxt = (idx + 1) % segments
        faces.append((idx, nxt, segments + nxt, segments + idx))
        faces.append((nxt, idx, bottom_cap))
        faces.append((segments + idx, segments + nxt, top_cap))
    return solid_mesh(name, vertices, faces, [mat])


def curved_arc_plate(
    name,
    z_bottom,
    z_top,
    r_inner,
    r_outer,
    start_deg,
    end_deg,
    mat,
    steps=6,
    rx_scale=1.0,
    ry_scale=1.0,
    offset_y=0.0,
):
    """Build a thick faceted arc segment around Z (0 deg = +X, -90 deg = -Y front)."""
    vertices = []
    for z in (z_bottom, z_top):
        for r in (r_inner, r_outer):
            for step in range(steps + 1):
                deg = start_deg + (end_deg - start_deg) * step / steps
                rad = math.radians(deg)
                vertices.append(
                    (
                        r * rx_scale * math.cos(rad),
                        offset_y + r * ry_scale * math.sin(rad),
                        z,
                    )
                )
    n = steps + 1
    # Ring offsets: 0=bot_in, n=bot_out, 2n=top_in, 3n=top_out.
    faces = []
    for i in range(steps):
        # Outer wall, inner wall, top rim, bottom rim.
        faces.extend(
            [
                (n + i, n + i + 1, 3 * n + i + 1, 3 * n + i),
                (i, 2 * n + i, 2 * n + i + 1, i + 1),
                (2 * n + i, 3 * n + i, 3 * n + i + 1, 2 * n + i + 1),
                (i, i + 1, n + i + 1, n + i),
            ]
        )
    # End caps at start and end angles.
    faces.extend(
        [
            (0, n, 3 * n, 2 * n),
            (steps, 2 * n + steps, 3 * n + steps, n + steps),
        ]
    )
    return solid_mesh(name, vertices, faces, [mat])


def heavy_armor():
    """Soldier's frontline layered ceramic cuirass: overlapping slabs, armored gorget, angular cowls."""
    ceramic = material('Frontline glacier ceramic', (0.22, 0.34, 0.41), metal=0.28)
    upper = material('Upper brow ceramic', (0.28, 0.41, 0.48), metal=0.32)
    chassis = material('Basalt alloy sub-frame', (0.062, 0.095, 0.128), metal=0.46)
    edge = material('Frosted clamp alloy', (0.40, 0.53, 0.60), metal=0.62)
    ochre = material('Frontline unit ochre', (0.54, 0.25, 0.058))
    amber = material('Frontline amber tally', (0.85, 0.36, 0.06), emission=1.1)

    # Dark alloy torso harness wrapping the mantle, clear of arm swings (|x| <= 0.34).
    chamfered_plate('Armor core torso', (0, -0.015, 0.98), (0.56, 0.52, 0.50), chassis, 0.028)

    # Stepped two-tier overlapping glacier-blue ceramic chest slabs.
    upper_chest = chamfered_plate(
        'Upper chest slab', (0, -0.335, 1.10), (0.50, 0.11, 0.22), upper, 0.022
    )
    upper_chest.rotation_euler.x = 0.12
    lower_chest = chamfered_plate(
        'Lower chest slab', (0, -0.355, 0.86), (0.48, 0.10, 0.24), ceramic, 0.020
    )
    lower_chest.rotation_euler.x = -0.10

    # Twin horizontal frontline unit slits on upper chest brow (matching heavy shield).
    chamfered_plate('Chest ochre plate', (0, -0.395, 1.11), (0.20, 0.022, 0.062), ochre, 0.006)
    for z in (1.08, 1.14):
        box('Chest amber slit', (0, -0.407, z), (0.13, 0.012, 0.015), amber)

    # Armored hexagonal throat gorget framing the collar without obstructing head rotation.
    chamfered_plate('Armored gorget', (0, -0.18, 1.26), (0.40, 0.24, 0.11), chassis, 0.022)
    chamfered_plate('Gorget front lip', (0, -0.295, 1.265), (0.28, 0.055, 0.085), edge, 0.012)

    # Layered dorsal ceramic back plates (staying within y <= 0.34 for holstered shields/muskets).
    chamfered_plate('Upper back slab', (0, 0.275, 1.09), (0.50, 0.10, 0.24), upper, 0.020)
    chamfered_plate('Lower back slab', (0, 0.290, 0.85), (0.48, 0.095, 0.24), ceramic, 0.018)
    box('Rear unit amber slit', (0, 0.332, 1.11), (0.16, 0.014, 0.024), amber)

    # The harness runs down either side of the battery and closes under it.
    for side in (-1, 1):
        chamfered_plate(
            'Dorsal runner', (side * 0.195, 0.326, 1.085), (0.046, 0.024, 0.204), chassis, 0.008
        )
        box('Runner enamel', (side * 0.195, 0.339, 1.10), (0.022, 0.006, 0.093), ochre)
        for z in (0.795, 0.847, 0.899):
            louvre = chamfered_plate(
                'Heat sink vane', (side * 0.106, 0.338, z), (0.162, 0.017, 0.032), chassis, 0.006
            )
            louvre.rotation_euler.y = -side * 0.18
        chamfered_plate(
            'Shoulder inlay', (side * 0.35, 0.172, 1.269), (0.12, 0.018, 0.032), ochre, 0.007
        )
    chamfered_plate('Power cell bezel', (0, 0.324, 1.11), (0.257, 0.019, 0.094), chassis, 0.009)
    chamfered_plate('Spine lock', (0, 0.339, 0.855), (0.048, 0.024, 0.174), edge, 0.008)

    # Broad angular shoulder cowls & segmented hip tasset plates.
    for side in (-1, 1):
        cowl = chamfered_plate(
            'Shoulder cowl', (side * 0.335, -0.01, 1.27), (0.24, 0.36, 0.115), upper, 0.022
        )
        cowl.rotation_euler.y = side * -0.20
        chamfered_plate(
            'Shoulder clamp bolt', (side * 0.345, -0.01, 1.335), (0.078, 0.15, 0.036), edge, 0.008
        )
        chamfered_plate(
            'Side armor clamp', (side * 0.305, -0.01, 0.97), (0.10, 0.46, 0.44), chassis, 0.018
        )
        tasset = chamfered_plate(
            'Hip tasset plate', (side * 0.285, -0.10, 0.71), (0.25, 0.35, 0.135), ceramic, 0.016
        )
        tasset.rotation_euler.y = side * -0.18
    chamfered_plate('Front hip skirt', (0, -0.365, 0.70), (0.34, 0.078, 0.135), chassis, 0.014)


def heavy_helmet():
    """Soldier's frontline ceramic cowl: stepped brow visor, armored cheeks, crown ridge between horns."""
    ceramic = material('Frontline glacier ceramic', (0.22, 0.34, 0.41), metal=0.28)
    upper = material('Upper brow ceramic', (0.28, 0.41, 0.48), metal=0.32)
    chassis = material('Basalt alloy sub-frame', (0.062, 0.095, 0.128), metal=0.46)
    edge = material('Frosted clamp alloy', (0.40, 0.53, 0.60), metal=0.62)
    amber = material('Frontline amber tally', (0.85, 0.36, 0.06), emission=1.1)

    # Heavy forward-projecting angular brow visor above the large glowing eyes.
    brow = chamfered_plate(
        'Armored brow visor', (0, -0.255, 1.815), (0.68, 0.17, 0.125), upper, 0.022
    )
    brow.rotation_euler.x = -0.14
    chamfered_plate('Brow under-bezel', (0, -0.295, 1.765), (0.62, 0.085, 0.048), chassis, 0.010)
    for z in (1.805, 1.840):
        box('Brow amber slit', (0, -0.345, z), (0.16, 0.014, 0.015), amber)

    # Armored temple & cheek plates framing the face while leaving the eyes fully open.
    for side in (-1, 1):
        chamfered_plate(
            'Cheek armor plate', (side * 0.405, -0.02, 1.61), (0.105, 0.48, 0.38), ceramic, 0.020
        )
        chamfered_plate(
            'Cheek clamp lug', (side * 0.460, -0.04, 1.64), (0.036, 0.18, 0.085), edge, 0.009
        )
        # Horn-base collar ring cleanly framing each sensory horn at x = +-0.28, y = 0.015.
        ring = cone(
            'Horn base collar', (side * 0.28, 0.015, 1.82), 0.105, 0.060, chassis, top=0.092
        )
        ring.rotation_euler.x = 0

    # Stepped central crown spine strictly between the sensory horns (|x| <= 0.18).
    chamfered_plate('Crown spine base', (0, 0.01, 1.915), (0.34, 0.56, 0.095), chassis, 0.018)
    chamfered_plate('Crown spine plate', (0, -0.01, 1.970), (0.24, 0.50, 0.065), upper, 0.014)

    # Layered rear cranial armor shell with subtle rear unit beacon bar.
    chamfered_plate('Occipital armor plate', (0, 0.285, 1.66), (0.64, 0.125, 0.42), ceramic, 0.022)
    chamfered_plate('Rear ridge cap', (0, 0.335, 1.74), (0.46, 0.065, 0.24), chassis, 0.014)
    # A central lens and stepped cooling fins echo the paired dorsal runners.
    bronze = material('Hammered seal', (0.56, 0.28, 0.095), metal=0.53)
    for radius, depth, y, mat in [
        (0.098, 0.018, 0.367, edge),
        (0.076, 0.012, 0.377, chassis),
        (0.052, 0.012, 0.385, bronze),
        (0.032, 0.010, 0.393, amber),
    ]:
        lens = cone('Occipital lens', (0, y, 1.745), radius, depth, mat, top=radius * 0.90)
        lens.rotation_euler.x = -math.pi / 2
    for side in (-1, 1):
        for i in range(3):
            vane = chamfered_plate(
                'Cooling fin',
                (side * (0.13 + 0.034 * i), 0.371, 1.745),
                (0.019, 0.016, 0.105 + i * 0.024),
                upper,
                0.004,
            )
            vane.rotation_euler.y = side * 0.22
        chamfered_plate(
            'Rear temple band', (side * 0.273, 0.345, 1.68), (0.047, 0.021, 0.294), chassis, 0.008
        )
        box('Temple tally', (side * 0.273, 0.357, 1.71), (0.024, 0.006, 0.082), bronze)
    for i in range(3):
        chamfered_plate(
            'Neck lamella',
            (0, 0.348, 1.477 + i * 0.055),
            (0.36 + 0.034 * i, 0.028, 0.05),
            upper,
            0.009,
        )


def mining_gear():
    """Miner's deep-seam harness: insulated basalt vest, ceramic blast baffle, dorsal filter pack."""
    vest = material('Insulated basalt weave', (0.062, 0.076, 0.092))
    ceramic = material('Miner slate ceramic', (0.22, 0.32, 0.38), metal=0.26)
    frame = material('Salvaged alloy frame', (0.14, 0.20, 0.24), metal=0.52)
    ochre = material('Miner hazard ochre', (0.58, 0.31, 0.068))
    gauge = material('Seam frost marker', (0.14, 0.68, 0.72), emission=0.85)

    # Insulated heavy basalt work bib wrapping the mantle cleanly (inradius clears mantle at all z).
    frustum_shell('Insulated miner vest', 0.66, 1.23, 0.420, 0.395, 0.285, 0.270, vest)

    # Asymmetric bolted ceramic blast baffle across the chest and shoulders.
    baffle = chamfered_plate(
        'Chest blast baffle', (0, -0.345, 1.01), (0.44, 0.095, 0.32), ceramic, 0.020
    )
    baffle.rotation_euler.x = 0.06
    chamfered_plate('Chest clamp frame', (0, -0.385, 1.07), (0.46, 0.035, 0.072), frame, 0.009)
    box('Miner hazard chest band', (0, -0.400, 0.93), (0.34, 0.018, 0.052), ochre)
    box('Frost seam gauge', (-0.13, -0.405, 1.07), (0.065, 0.014, 0.026), gauge)

    # Reinforced shoulder straps and protective shoulder yoke pads.
    for side in (-1, 1):
        pad = chamfered_plate(
            'Shoulder yoke pad', (side * 0.275, -0.01, 1.235), (0.16, 0.30, 0.075), frame, 0.016
        )
        pad.rotation_euler.y = side * -0.18
        box('Shoulder hazard stripe', (side * 0.28, -0.08, 1.275), (0.085, 0.10, 0.016), ochre)
        # Compact hip methane-sample canister clipped to the work belt.
        pod = cone(
            'Hip filter canister', (side * 0.365, -0.06, 0.75), 0.058, 0.17, frame, top=0.054
        )
        pod.rotation_euler.x = 0

    # Utility belt and dorsal twin-canister methane filter pack on the upper back.
    frustum_shell('Utility work belt', 0.72, 0.81, 0.418, 0.398, 0.398, 0.378, frame)
    chamfered_plate('Dorsal pack chassis', (0, 0.285, 1.01), (0.40, 0.11, 0.34), ceramic, 0.020)
    for side in (-1, 1):
        tank = cone('Dorsal filter tank', (side * 0.12, 0.335, 1.00), 0.068, 0.28, frame, top=0.062)
        tank.rotation_euler.x = 0
        box('Tank hazard collar', (side * 0.12, 0.340, 1.08), (0.142, 0.085, 0.032), ochre)


def miner_helmet():
    """Miner's hard-cap with twin horn clearance and a bright forward brow work-lamp."""
    shell = material('Miner slate ceramic', (0.24, 0.34, 0.40), metal=0.28)
    rim = material('Gunmetal hard-cap rim', (0.078, 0.112, 0.142), metal=0.48)
    ochre = material('Miner hazard ochre', (0.58, 0.31, 0.068))
    lamp = material('Mining work lamp', (1.0, 0.82, 0.46), emission=3.0)

    # Narrow central hard-cap dome seated cleanly between the sensory horns (|x| <= 0.19).
    chamfered_plate('Hard-cap crown', (0, 0.01, 1.915), (0.36, 0.58, 0.12), shell, 0.026)
    chamfered_plate('Crown ridge rib', (0, 0.01, 1.985), (0.12, 0.52, 0.042), ochre, 0.010)

    # Sturdy faceted brow rim and rear hard-hat skirt with open horn clearance.
    brow = chamfered_plate('Hard-cap brow rim', (0, -0.26, 1.795), (0.62, 0.14, 0.085), rim, 0.016)
    brow.rotation_euler.x = -0.10
    chamfered_plate('Rear hard-cap shell', (0, 0.27, 1.69), (0.60, 0.12, 0.32), shell, 0.022)
    chamfered_plate('Rear battery housing', (0, 0.335, 1.66), (0.26, 0.075, 0.15), rim, 0.014)

    for side in (-1, 1):
        chamfered_plate(
            'Temple dust guard', (side * 0.385, 0.04, 1.66), (0.075, 0.40, 0.26), shell, 0.016
        )
        box('Temple hazard strip', (side * 0.426, 0.04, 1.72), (0.014, 0.22, 0.042), ochre)

    # Prominent central mining headlamp mounted above the eyes.
    chamfered_plate('Headlamp housing', (0, -0.325, 1.835), (0.20, 0.11, 0.125), rim, 0.016)
    chamfered_plate(
        'Headlamp ochre collar', (0, -0.365, 1.835), (0.215, 0.035, 0.135), ochre, 0.008
    )
    chamfered_plate('Headlamp lens', (0, -0.386, 1.835), (0.145, 0.022, 0.078), lamp, 0.006)


def guard_armor():
    """Gelida Guard patrol cuirass: structured indigo coat, trapezoidal ceramic plates, watch bars."""
    coat = material('Gelida patrol weave', (0.065, 0.092, 0.148))
    ceramic = material('Gelida ceramic plate', (0.23, 0.35, 0.42), metal=0.26)
    frame = material('Guard graphite trim', (0.068, 0.105, 0.140), metal=0.46)
    ochre = material('Guard ochre enamel', (0.54, 0.25, 0.056))
    amber = material('Guard amber bar', (0.85, 0.36, 0.06), emission=1.2)

    # Structured formal Gelida patrol mantle coat wrapping the torso cleanly.
    frustum_shell('Gelida patrol coat', 0.64, 1.24, 0.422, 0.398, 0.282, 0.268, coat)
    # High structured standing collar.
    curved_arc_plate(
        'Standing guard collar',
        1.20,
        1.31,
        0.21,
        0.275,
        -45,
        225,
        frame,
        steps=8,
        rx_scale=1.08,
        ry_scale=1.0,
    )

    # Clean trapezoidal ceramic chest & back plates framed by vertical architectural ribs (no cross).
    chamfered_plate('Guard chest plate', (0, -0.345, 1.02), (0.44, 0.095, 0.38), ceramic, 0.020)
    chamfered_plate('Guard back plate', (0, 0.295, 1.02), (0.44, 0.095, 0.38), ceramic, 0.020)
    for side in (-1, 1):
        box('Chest framing rib', (side * 0.165, -0.392, 1.02), (0.042, 0.026, 0.34), frame)
        box('Back framing rib', (side * 0.165, 0.342, 1.02), (0.042, 0.026, 0.34), frame)
        # Structured angular epaulet plates.
        epaulet = chamfered_plate(
            'Guard epaulet', (side * 0.295, -0.01, 1.245), (0.175, 0.28, 0.072), ceramic, 0.016
        )
        epaulet.rotation_euler.y = side * -0.18
        box('Epaulet watch trim', (side * 0.305, -0.01, 1.285), (0.12, 0.18, 0.016), ochre)

    # Horizontal Gelida watch badge bar on upper chest & back.
    chamfered_plate('Guard chest badge', (0, -0.396, 1.12), (0.22, 0.022, 0.048), ochre, 0.006)
    box('Guard chest amber slit', (0, -0.408, 1.12), (0.14, 0.012, 0.018), amber)
    box('Guard back amber slit', (0, 0.348, 1.12), (0.16, 0.012, 0.020), amber)

    # Segmented patrol belt with trapezoidal clasp.
    frustum_shell('Guard patrol belt', 0.73, 0.81, 0.418, 0.396, 0.400, 0.378, frame)
    chamfered_plate('Guard belt clasp', (0, -0.398, 0.77), (0.15, 0.045, 0.095), ceramic, 0.010)


def guard_helmet():
    """Gelida Guard watch helm: sleek ceramic brow band and tall geometric fin crest between horns."""
    ceramic = material('Gelida ceramic plate', (0.23, 0.35, 0.42), metal=0.26)
    frame = material('Guard graphite trim', (0.068, 0.105, 0.140), metal=0.46)
    ochre = material('Guard ochre enamel', (0.54, 0.25, 0.056))
    amber = material('Guard amber bar', (0.85, 0.36, 0.06), emission=1.2)

    # Sleek chamfered ceramic brow band hugging above the glowing eyes.
    brow = chamfered_plate(
        'Guard brow band', (0, -0.25, 1.805), (0.58, 0.12, 0.088), ceramic, 0.018
    )
    brow.rotation_euler.x = -0.12
    box('Guard brow ochre stripe', (0, -0.310, 1.805), (0.34, 0.016, 0.030), ochre)

    # Streamlined temple plates & authoritative rear cranial neck-guard.
    for side in (-1, 1):
        chamfered_plate(
            'Guard temple plate', (side * 0.380, 0.03, 1.65), (0.068, 0.38, 0.30), ceramic, 0.016
        )
        box('Temple trim rail', (side * 0.418, 0.03, 1.66), (0.014, 0.28, 0.044), frame)
    chamfered_plate('Guard rear shell', (0, 0.275, 1.64), (0.58, 0.115, 0.38), ceramic, 0.020)
    chamfered_plate('Guard neck flange', (0, 0.295, 1.44), (0.52, 0.10, 0.11), frame, 0.016)

    # Tall architectural Gelida dorsal fin crest cleanly between the sensory horns (|x| <= 0.16).
    chamfered_plate('Crown saddle', (0, 0.01, 1.91), (0.32, 0.56, 0.085), frame, 0.016)
    # Tapered angular trapezoidal crest fin (Old Relay monolith geometry).
    crest_verts = [
        (-0.048, -0.24, 1.94),
        (0.048, -0.24, 1.94),
        (0.048, 0.26, 1.94),
        (-0.048, 0.26, 1.94),
        (-0.024, -0.17, 2.18),
        (0.024, -0.17, 2.18),
        (0.024, 0.22, 2.14),
        (-0.024, 0.22, 2.14),
    ]
    crest_faces = [
        (3, 2, 1, 0),
        (4, 5, 6, 7),
        (0, 1, 5, 4),
        (1, 2, 6, 5),
        (2, 3, 7, 6),
        (3, 0, 4, 7),
    ]
    solid_mesh('Gelida watch crest', crest_verts, crest_faces, [ceramic])
    box('Crest amber edge', (0, -0.212, 2.055), (0.030, 0.026, 0.165), amber)


def common_clothes():
    """Everyday insulated Plutonian travel tunic: layered slate weave, folded cowl, diagonal utility sash."""
    tunic = material('Insulated travel weave', (0.16, 0.23, 0.28))
    cowl = material('Charcoal basalt cowl', (0.068, 0.090, 0.114))
    strap = material('Woven utility strap', (0.048, 0.056, 0.068))
    trim = material('Weathered travel ochre', (0.42, 0.26, 0.12))
    clasp = material('Dull alloy clasp', (0.32, 0.40, 0.45), metal=0.46)

    # Layered matte insulated blue-gray travel tunic over the mantle.
    frustum_shell('Travel tunic body', 0.64, 1.23, 0.422, 0.398, 0.282, 0.268, tunic)
    # Thick folded weatherproof neck cowl.
    frustum_shell('Insulated neck cowl', 1.15, 1.27, 0.335, 0.300, 0.272, 0.250, cowl)
    # Subtle hem trim band at bottom of tunic.
    frustum_shell('Tunic hem trim', 0.63, 0.69, 0.432, 0.408, 0.418, 0.394, trim)

    # Wide woven utility belt + compact hip travel pouch.
    frustum_shell('Travel waist belt', 0.73, 0.81, 0.418, 0.396, 0.400, 0.378, strap)
    chamfered_plate('Belt utility clasp', (0, -0.398, 0.77), (0.11, 0.036, 0.072), clasp, 0.009)
    chamfered_plate('Hip travel pouch', (0.36, -0.09, 0.75), (0.095, 0.14, 0.13), trim, 0.014)

    # Asymmetric diagonal cross-body utility sash (single diagonal strap — zero cross).
    sash_front = chamfered_plate(
        'Front utility sash', (0, -0.340, 1.00), (0.085, 0.040, 0.54), strap, 0.009
    )
    sash_front.rotation_euler.y = 0.48
    sash_front.rotation_euler.x = 0.14
    sash_back = chamfered_plate(
        'Back utility sash', (0, 0.318, 1.00), (0.085, 0.040, 0.54), strap, 0.009
    )
    sash_back.rotation_euler.y = -0.48
    sash_back.rotation_euler.x = -0.14
    chamfered_plate('Sash chest toggle', (-0.06, -0.360, 1.08), (0.072, 0.032, 0.056), clasp, 0.008)


def explorer_hat():
    """Explorer's horned cold-shelf hat: wide hexagonal glare-brim with open horn ports & low faceted crown."""
    fabric = material('Weathered shelf weave', (0.18, 0.25, 0.30))
    underbrim = material('Dark glare-cut lining', (0.058, 0.076, 0.095))
    band = material('Explorer ochre band', (0.48, 0.28, 0.10))
    clasp = material('Survey brass-alloy tab', (0.36, 0.46, 0.51), metal=0.52)

    # Low faceted hexagonal crown seated cleanly between the sensory horns (|x| <= 0.19).
    frustum_shell('Explorer hat crown', 1.80, 1.99, 0.205, 0.265, 0.145, 0.195, fabric, segments=8)
    frustum_shell('Explorer hatband', 1.81, 1.865, 0.212, 0.272, 0.204, 0.264, band, segments=8)

    # Wide cold-shelf glare-brim built as four joined angular panels leaving clean open notches
    # around both sensory horns at (+-0.28, +0.015).
    front_brim = chamfered_plate(
        'Front glare brim', (0, -0.295, 1.800), (0.78, 0.28, 0.048), fabric, 0.012
    )
    front_brim.rotation_euler.x = -0.14
    rear_brim = chamfered_plate(
        'Rear weather brim', (0, 0.275, 1.795), (0.74, 0.26, 0.046), fabric, 0.012
    )
    rear_brim.rotation_euler.x = 0.16
    for side in (-1, 1):
        # Outer side wing flanking outside each horn (x = +-0.43), leaving the horn port open!
        wing = chamfered_plate(
            'Side brim wing', (side * 0.435, 0.015, 1.798), (0.14, 0.42, 0.044), fabric, 0.011
        )
        wing.rotation_euler.y = side * -0.16
        box('Horn port collar trim', (side * 0.28, -0.135, 1.818), (0.13, 0.032, 0.028), underbrim)

    # Compact survey glare-tab fastener on the front hatband.
    chamfered_plate('Survey brim clasp', (0, -0.285, 1.845), (0.11, 0.036, 0.052), clasp, 0.008)


def robes():
    """Mystic's contemplative vestments: long midnight-indigo drape, sculpted frost cowl, subtle cyan trim."""
    robe = material('Nocturnal indigo weave', (0.10, 0.115, 0.225))
    cowl = material('Frost-slate cowl weave', (0.24, 0.34, 0.42))
    sash = material('Deep astral stole', (0.055, 0.065, 0.135))
    thread = material('Subtle phosphor trim', (0.16, 0.68, 0.64), emission=0.65)

    # Flowing full-length faceted robe draping cleanly over the mantle (inradius clears mantle everywhere).
    frustum_shell('Mystic robe body', 0.50, 1.23, 0.450, 0.425, 0.285, 0.270, robe)
    frustum_shell('Robe hem band', 0.49, 0.55, 0.458, 0.434, 0.444, 0.420, cowl)

    # Sculpted geometric shoulder cowl framing the neck and upper chest.
    frustum_shell('Mystic shoulder cowl', 1.10, 1.28, 0.385, 0.345, 0.280, 0.258, cowl)
    # Raised rear contemplation hood-fold resting behind the neck (clear of head/horns).
    hood = chamfered_plate('Folded cowl hood', (0, 0.275, 1.24), (0.36, 0.14, 0.13), cowl, 0.022)
    hood.rotation_euler.x = 0.24

    # Twin parallel vertical contemplation ribbons (parallel pair — zero cross!).
    for side in (-1, 1):
        front_ribbon = chamfered_plate(
            'Front stole ribbon', (side * 0.125, -0.372, 0.86), (0.075, 0.038, 0.62), sash, 0.008
        )
        front_ribbon.rotation_euler.x = 0.19
        box('Front phosphor thread', (side * 0.125, -0.392, 0.86), (0.018, 0.012, 0.56), thread)
        back_ribbon = chamfered_plate(
            'Back stole ribbon', (side * 0.125, 0.348, 0.86), (0.075, 0.038, 0.62), sash, 0.008
        )
        back_ribbon.rotation_euler.x = -0.19
        box('Back phosphor thread', (side * 0.125, 0.368, 0.86), (0.018, 0.012, 0.56), thread)

    # Subtle woven waist cord binding the robe.
    frustum_shell('Mystic waist cord', 0.78, 0.83, 0.408, 0.384, 0.398, 0.374, sash)


def fine_clothes():
    """Trader's tailored Gelida merchant coat: slate-teal asymmetric lapel, silver collar, crystal pin."""
    coat = material('Tailored teal-slate weave', (0.16, 0.28, 0.35))
    lining = material('Deep midnight under-tunic', (0.060, 0.088, 0.122))
    collar_mat = material('Silver-frost weave', (0.40, 0.52, 0.58))
    trim = material('Burnished ochre trim', (0.64, 0.36, 0.10), metal=0.44)
    crystals = crystal_materials()

    # Tailored double-layered merchant coat wrapping cleanly over the mantle.
    frustum_shell('Tailored merchant coat', 0.62, 1.23, 0.426, 0.402, 0.284, 0.270, coat)
    frustum_shell('Merchant coat hem trim', 0.61, 0.67, 0.436, 0.412, 0.422, 0.398, trim)

    # Asymmetric folded diagonal lapel across the front chest (distinctive civic tailoring).
    lapel = chamfered_plate(
        'Asymmetric front lapel', (0.045, -0.340, 1.03), (0.32, 0.065, 0.34), lining, 0.014
    )
    lapel.rotation_euler.y = -0.24
    lapel.rotation_euler.x = 0.14
    lapel_edge = chamfered_plate(
        'Lapel ochre piping', (-0.095, -0.365, 1.04), (0.032, 0.034, 0.36), trim, 0.006
    )
    lapel_edge.rotation_euler.y = -0.24
    lapel_edge.rotation_euler.x = 0.14

    # High crisp standing silver-frost collar with warm burnished rim.
    curved_arc_plate(
        'Tailored standing collar',
        1.20,
        1.32,
        0.215,
        0.278,
        -35,
        215,
        collar_mat,
        steps=8,
        rx_scale=1.08,
        ry_scale=1.0,
    )
    curved_arc_plate(
        'Collar ochre rim',
        1.305,
        1.335,
        0.218,
        0.282,
        -35,
        215,
        trim,
        steps=8,
        rx_scale=1.08,
        ry_scale=1.0,
    )

    # Structured tailored shoulder accents (sleek civic silhouette, not heavy armor).
    for side in (-1, 1):
        sh = chamfered_plate(
            'Tailored shoulder cap',
            (side * 0.295, -0.01, 1.235),
            (0.145, 0.26, 0.055),
            collar_mat,
            0.012,
        )
        sh.rotation_euler.y = side * -0.18
        box('Shoulder piping', (side * 0.305, -0.01, 1.268), (0.035, 0.22, 0.014), trim)

    # Layered merchant sash-belt with burnished front & rear clasps + crystal lapel pin.
    frustum_shell('Merchant waist sash', 0.74, 0.82, 0.416, 0.394, 0.398, 0.376, lining)
    chamfered_plate('Merchant belt clasp', (0, -0.402, 0.78), (0.15, 0.038, 0.085), trim, 0.010)
    chamfered_plate('Merchant rear belt plate', (0, 0.388, 0.78), (0.20, 0.030, 0.068), trim, 0.008)
    sliver('Crystal lapel pin', (0.11, -0.386, 1.12), (0.045, 0.042, 0.058), crystals)


def clan_attire(*, hunter):
    """A shared basalt robe cut to a slant, or cropped for a hunter's stride."""
    cloth = material('Clan charcoal weave', (0.042, 0.036, 0.050))
    wrap = material('Split shale wrap', (0.135, 0.105, 0.122))
    strap = material('Bound hide', (0.090, 0.047, 0.028))
    trim = material('Ochre selvage', (0.65, 0.245, 0.038), emission=0.24)
    clasp = material('Hammered copper catch', (0.52, 0.228, 0.066), metal=0.48)

    # The low side of the caster's hem follows the fall of the shoulder wrap.
    hem, slope = (0.645, 0.0) if hunter else (0.535, 0.27)
    radius = 0.430 if hunter else 0.455
    frustum_shell('Clan robe', hem, 1.24, radius, radius - 0.02, 0.30, 0.28, cloth, slope=slope)
    frustum_shell(
        'Bound hem',
        hem - 0.01,
        hem + 0.033,
        radius + 0.008,
        radius - 0.012,
        radius,
        radius - 0.020,
        trim,
        slope=slope,
    )
    frustum_shell('Hide waist strap', 0.725, 0.811, 0.428, 0.406, 0.409, 0.387, strap)
    for side in (-1, 1):
        chamfered_plate('Belt catch', (0, side * 0.387, 0.77), (0.115, 0.034, 0.072), clasp, 0.01)

    if hunter:
        plate = material('Flaked ironstone', (0.245, 0.195, 0.172), metal=0.30)
        frustum_shell('Hunter neck wrap', 1.16, 1.28, 0.34, 0.32, 0.275, 0.255, wrap)
        for side in (-1, 1):
            shoulder = chamfered_plate(
                'Hunter shoulder shell',
                (side * 0.321, 0, 1.232),
                (0.218, 0.36, 0.098),
                plate,
                0.022,
            )
            shoulder.rotation_euler.y = side * 0.34
            # Three short overlapping lames on each face leave both arms free.
            for i in range(3):
                z = 0.867 + i * 0.114
                y = side * (0.365 - i * 0.020)
                lame = chamfered_plate(
                    'Hunter lame', (0, y, z), (0.345 + i * 0.059, 0.064, 0.14), plate, 0.016
                )
                lame.rotation_euler.x = side * 0.31
                for x in (-0.112, 0.112):
                    box(
                        'Lame binding', (x, y + side * 0.035, z), (0.041, 0.018, 0.116), strap
                    ).rotation_euler.x = side * 0.31
            chamfered_plate(
                'Ochre throat guard', (0, side * 0.32, 1.183), (0.28, 0.048, 0.061), trim, 0.012
            )
    else:
        # Stagger the folds down one shoulder. Carry the bias onto the back.
        frustum_shell(
            'Caster shoulder wrap', 1.055, 1.235, 0.39, 0.35, 0.315, 0.29, wrap, slope=0.24
        )
        frustum_shell('Fold binding', 1.048, 1.096, 0.396, 0.356, 0.38, 0.342, trim, slope=0.24)
        frustum_shell('Rolled collar', 1.163, 1.283, 0.362, 0.323, 0.27, 0.252, cloth, slope=0.11)
        for side in (-1, 1):
            sling = chamfered_plate(
                'Caster sling', (0, side * 0.352, 0.945), (0.096, 0.041, 0.48), strap, 0.008
            )
            sling.rotation_euler.y = -0.68
            sling.rotation_euler.x = side * 0.18
            catch = chamfered_plate(
                'Sling catch', (-0.065, side * 0.367, 1.024), (0.118, 0.038, 0.063), clasp, 0.009
            )
            catch.rotation_euler.y = -0.68


BUILDERS = {
    CLAN_CASTER_ROBES: lambda: clan_attire(hunter=False),
    CLAN_HUNTER_ARMOR: lambda: clan_attire(hunter=True),
    HEAVY_ARMOR: heavy_armor,
    HEAVY_HELMET: heavy_helmet,
    MINING_GEAR: mining_gear,
    MINER_HELMET: miner_helmet,
    GUARD_ARMOR: guard_armor,
    GUARD_HELMET: guard_helmet,
    COMMON_CLOTHES: common_clothes,
    EXPLORER_HAT: explorer_hat,
    ROBES: robes,
    FINE_CLOTHES: fine_clothes,
}
