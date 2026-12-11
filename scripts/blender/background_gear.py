"""Procedural Blender art for the backgrounds roster weapons and shields.

All six pieces follow Pluto's constructed material language — fired basalt,
salvaged Relay alloy, cold glacier-blue ceramic plates, woven basalt fibre,
and concentrated amber/cyan accents — rather than Earth medieval forms.
"""

import math

import bmesh
import bpy
from asset_helpers import box, cone, material
from carapace_shield import forearm_strap
from musket import chamfered_plate
from scatter_pistol import crystal_materials, sliver

DAGGER = 'dagger'
LONGSWORD = 'longsword'
HALBERD = 'halberd'
PICKAXE = 'pickaxe'
HEAVY_SHIELD = 'heavy_shield'
LIGHT_SHIELD = 'light_shield'

ONE_HAND_WEAPONS = (DAGGER, LONGSWORD, PICKAXE)
SHIELDS = (HEAVY_SHIELD, LIGHT_SHIELD)
NAMES = (DAGGER, LONGSWORD, HALBERD, PICKAXE, HEAVY_SHIELD, LIGHT_SHIELD)


def solid_mesh(name, vertices, faces, materials, face_materials=None):
    """Build a closed faceted mesh with guaranteed outward normals."""
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    for mat in materials:
        mesh.materials.append(mat)
    if face_materials is not None:
        for face, mat_index in zip(mesh.polygons, face_materials):
            face.material_index = mat_index
    return obj


def lofted_quads(name, rings, mat, cap_start=True, cap_end=True):
    """Loft a sequence of 4-vertex cross-sections into a closed faceted solid."""
    vertices = [point for ring in rings for point in ring]
    faces = []
    if cap_start:
        faces.append((3, 2, 1, 0))
    for ring in range(len(rings) - 1):
        base = ring * 4
        for index in range(4):
            following = (index + 1) % 4
            faces.append((base + index, base + following, base + 4 + following, base + 4 + index))
    if cap_end:
        last = (len(rings) - 1) * 4
        faces.append((last, last + 1, last + 2, last + 3))
    return solid_mesh(name, vertices, faces, [mat])


def prism_plate(name, outline_xz, front_y, back_y, bevel_scale, bevel_y, mats):
    """Build a faceted convex ceramic/alloy plate from a closed (x, z) outline."""
    count = len(outline_xz)
    cx = sum(p[0] for p in outline_xz) / count
    cz = sum(p[1] for p in outline_xz) / count
    vertices = []
    for scale, y in [(bevel_scale, front_y), (1.0, bevel_y), (1.0, back_y)]:
        for x, z in outline_xz:
            vertices.append((cx + (x - cx) * scale, y, cz + (z - cz) * scale))
    front_cap = len(vertices)
    vertices.append((cx, front_y - 0.014, cz))
    back_cap = len(vertices)
    vertices.append((cx, back_y + 0.010, cz))

    faces, colors = [], []
    for idx in range(count):
        nxt = (idx + 1) % count
        faces.append((idx, front_cap, nxt))
        colors.append(0)
        # Beveled perimeter slope (material 1: edge/rim).
        faces.append((count + idx, idx, nxt, count + nxt))
        colors.append(1)
        # Perimeter thickness edge (material 1) and back face (material 2).
        r1, r2 = count, 2 * count
        faces.extend(
            [
                (r1 + idx, r1 + nxt, r2 + nxt, r2 + idx),
                (r2 + idx, r2 + nxt, back_cap),
            ]
        )
        colors.extend([1, 2])
    return solid_mesh(name, vertices, faces, mats, colors)


def dagger():
    """Trader's compact ice-cleaver knife: faceted shard blade clamped in split ceramic jaws."""
    blade_mat = material('Cleaved frosted alloy', (0.48, 0.66, 0.72), metal=0.72)
    enamel = material('Glacier ceramic cheek', (0.22, 0.34, 0.41), metal=0.20)
    chassis = material('Graphite clamp chassis', (0.068, 0.102, 0.135), metal=0.44)
    wrap = material('Basalt weave wrap', (0.034, 0.050, 0.064))
    ochre = material('Caravan ochre tab', (0.56, 0.29, 0.078))
    crystals = crystal_materials()

    # Angular stepped crystal-cleavage blade profile (no medieval crossguard or leaf blade).
    sections = [
        (-0.085, 0.056, 0.022),
        (-0.165, 0.070, 0.024),
        (-0.315, 0.058, 0.020),
        (-0.425, 0.034, 0.014),
    ]
    vertices = []
    for y, width, ridge in sections:
        vertices.extend(
            [
                (0, y, ridge),
                (-width, y, 0),
                (0, y, -ridge),
                (width, y, 0),
            ]
        )
    tip = len(vertices)
    vertices.append((0, -0.52, 0))
    faces = [(3, 2, 1, 0)]
    for ring in range(len(sections) - 1):
        base = ring * 4
        for idx in range(4):
            nxt = (idx + 1) % 4
            faces.append((base + idx, base + nxt, base + 4 + nxt, base + 4 + idx))
    last = (len(sections) - 1) * 4
    faces.extend((last + idx, last + (idx + 1) % 4, tip) for idx in range(4))
    solid_mesh('Dagger blade', vertices, faces, [blade_mat])

    # Split enamel clamp jaws gripping the blade root (echoing scatter pistol construction).
    chamfered_plate('Clamp collar', (0, -0.092, 0), (0.112, 0.058, 0.064), chassis, 0.012)
    for side in (-1, 1):
        jaw = chamfered_plate(
            'Ceramic jaw', (side * 0.036, -0.165, 0), (0.042, 0.148, 0.052), enamel, 0.010
        )
        jaw.rotation_euler.z = side * 0.12
        box('Clamp fastener', (side * 0.054, -0.105, 0), (0.014, 0.024, 0.048), ochre)

    # Small recessed crystal sliver nested between the jaws along the blade channel.
    sliver('Tang crystal sliver', (0, -0.168, 0.026), (0.038, 0.085, 0.024), crystals)
    sliver('Tang crystal underside', (0, -0.168, -0.026), (0.038, 0.085, 0.024), crystals)

    # Compact wrapped grip centered at wrist origin and angular chisel heel cap.
    box('Hand wrap', (0, 0, 0), (0.074, 0.148, 0.068), wrap)
    for y in (-0.044, 0.044):
        box('Grip clamp ring', (0, y, 0), (0.080, 0.016, 0.074), chassis)
    chamfered_plate('Hex heel cap', (0, 0.098, 0), (0.080, 0.052, 0.062), enamel, 0.014)


def longsword():
    """Soldier's frontline war-blade: ceramic-shrouded alloy blade with angular forward shroud."""
    steel = material('Salvaged Relay blade alloy', (0.48, 0.66, 0.72), metal=0.74)
    enamel = material('Frontline glacier ceramic', (0.21, 0.33, 0.40), metal=0.22)
    chassis = material('Blue graphite chassis', (0.064, 0.098, 0.130), metal=0.44)
    wrap = material('Basalt weave wrap', (0.034, 0.050, 0.064))
    ochre = material('Frontline ochre enamel', (0.52, 0.24, 0.058))
    amber = material('Unit amber status bar', (0.82, 0.34, 0.06), emission=1.1)

    # Broad geometric frontline blade with angular stepped shoulders and clip-chisel point.
    sections = [
        (-0.105, 0.082, 0.030),
        (-0.240, 0.098, 0.034),
        (-0.640, 0.086, 0.030),
        (-0.800, 0.068, 0.024),
        (-0.865, 0.042, 0.016),
    ]
    vertices = []
    for y, width, ridge in sections:
        vertices.extend(
            [
                (0, y, ridge),
                (-width, y, 0),
                (0, y, -ridge),
                (width, y, 0),
            ]
        )
    tip = len(vertices)
    vertices.append((0, -0.94, 0))
    faces = [(3, 2, 1, 0)]
    for ring in range(len(sections) - 1):
        base = ring * 4
        for idx in range(4):
            nxt = (idx + 1) % 4
            faces.append((base + idx, base + nxt, base + 4 + nxt, base + 4 + idx))
    last = (len(sections) - 1) * 4
    faces.extend((last + idx, last + (idx + 1) % 4, tip) for idx in range(4))
    solid_mesh('Longsword blade', vertices, faces, [steel])

    # Bolted graphite core spine + ceramic cheek plates (echoing Barracks musket housing).
    chamfered_plate('Blade chassis spine', (0, -0.36, 0), (0.054, 0.46, 0.052), chassis, 0.011)
    for side in (-1, 1):
        cheek = chamfered_plate(
            'Ceramic blade shroud', (side * 0.048, -0.215, 0), (0.044, 0.21, 0.056), enamel, 0.011
        )
        cheek.rotation_euler.z = side * -0.09
        # Forward-swept angular wrist-deflector fins (no medieval crossguard quillons).
        fin = chamfered_plate(
            'Forward wrist shroud', (side * 0.096, -0.125, 0), (0.076, 0.086, 0.062), chassis, 0.012
        )
        fin.rotation_euler.z = side * -0.48
        box('Unit tally stripe', (side * 0.058, -0.225, 0.028), (0.014, 0.095, 0.010), ochre)
    # Concentrated warm amber indicator slit embedded along the spine housing.
    for z in (-0.027, 0.027):
        box('Spine amber slit', (0, -0.30, z), (0.018, 0.12, 0.008), amber)

    # Sturdy insulated grip centered at wrist origin and chamfered angular counterweight block.
    box('Hand wrap', (0, 0, 0), (0.084, 0.182, 0.078), wrap)
    for y in (-0.062, -0.020, 0.022, 0.064):
        box('Grip rib', (0, y, 0), (0.090, 0.014, 0.084), chassis)
    chamfered_plate('Angular counterweight', (0, 0.135, 0), (0.105, 0.090, 0.074), enamel, 0.016)
    box('Counterweight band', (0, 0.135, 0), (0.110, 0.024, 0.078), chassis)


def halberd(grip, hand_spacing):
    """Gelida Guard polearm: Relay-alloy shaft, trapezoidal ceramic cleaver (-Z), breaching wedge (+Z), lance spike (-Y)."""
    shaft_mat = material('Relay alloy pole', (0.13, 0.21, 0.26), metal=0.58)
    wrap_mat = material('Basalt weave wrap', (0.036, 0.052, 0.064))
    chassis_mat = material('Guard graphite housing', (0.070, 0.108, 0.142), metal=0.46)
    enamel_mat = material('Gelida ceramic plate', (0.23, 0.35, 0.42), metal=0.24)
    edge_mat = material('Frosted cutting alloy', (0.50, 0.68, 0.74), metal=0.78)
    ochre_mat = material('Guard ochre plate', (0.54, 0.25, 0.056))
    amber_mat = material('Guard amber bar', (0.85, 0.36, 0.06), emission=1.2)

    x, rear, z = grip

    # Octagonal salvaged-Relay alloy shaft with expansion collars and hexagonal butt-shoe.
    shaft = cone('Octagonal polearm shaft', (x, rear - 0.68, z), 0.036, 1.84, shaft_mat, top=0.034)
    shaft.rotation_euler.x = math.pi / 2
    box('Rear hand wrap', (x, rear, z), (0.094, 0.20, 0.088), wrap_mat)
    box('Forward hand wrap', (x, rear - hand_spacing, z), (0.094, 0.20, 0.088), wrap_mat)
    for y_collar in (rear - 0.58, rear - 1.02):
        collar = cone('Shaft collar', (x, y_collar, z), 0.046, 0.065, chassis_mat, top=0.046)
        collar.rotation_euler.x = math.pi / 2
    chamfered_plate(
        'Butt counterweight', (x, rear + 0.22, z), (0.094, 0.115, 0.094), chassis_mat, 0.016
    )
    butt = cone('Hex butt shoe', (x, rear + 0.31, z), 0.042, 0.090, enamel_mat, top=0.016)
    butt.rotation_euler.x = -math.pi / 2

    # Bolted angular ceramic-and-graphite polearm chassis head (Old Relay / Gelida framing).
    head_y = rear - 1.50
    chamfered_plate('Head chassis', (x, head_y, z), (0.106, 0.34, 0.124), chassis_mat, 0.018)
    for side in (-1, 1):
        chamfered_plate(
            'Chassis side panel',
            (x + side * 0.050, head_y + 0.02, z),
            (0.024, 0.25, 0.088),
            enamel_mat,
            0.009,
        )
        box('Chassis rail', (x + side * 0.044, head_y + 0.28, z), (0.020, 0.28, 0.052), chassis_mat)
        box(
            'Guard ochre tab',
            (x + side * 0.062, head_y + 0.08, z),
            (0.008, 0.078, 0.048),
            ochre_mat,
        )
        box(
            'Guard amber bar',
            (x + side * 0.063, head_y - 0.04, z),
            (0.008, 0.095, 0.020),
            amber_mat,
        )

    # Stepped hexagonal/faceted thrusting lance spike emerging from a flared ceramic collar.
    muzzle = cone('Spike collar', (x, head_y - 0.18, z), 0.058, 0.080, enamel_mat, top=0.044)
    muzzle.rotation_euler.x = math.pi / 2
    spike_verts = []
    for y, hw, hz in [
        (head_y - 0.20, 0.036, 0.054),
        (head_y - 0.33, 0.026, 0.040),
        (head_y - 0.41, 0.016, 0.024),
    ]:
        spike_verts.extend(
            [
                (x + hw, y, z),
                (x, y, z + hz),
                (x - hw, y, z),
                (x, y, z - hz),
            ]
        )
    tip_idx = len(spike_verts)
    spike_verts.append((x, rear - 1.98, z))
    spike_faces = [(3, 2, 1, 0)]
    for ring in range(2):
        base = ring * 4
        for idx in range(4):
            nxt = (idx + 1) % 4
            spike_faces.append((base + idx, base + nxt, base + 4 + nxt, base + 4 + idx))
    spike_faces.extend((8 + idx, 8 + (idx + 1) % 4, tip_idx) for idx in range(4))
    solid_mesh('Thrusting spike', spike_verts, spike_faces, [edge_mat])

    # Angular trapezoidal cleaver-axe blade (-Z) — geometric constructed planes, not medieval bearded axe.
    axe_inner = [
        (0.15, -0.055, 0.034),
        (0.05, -0.120, 0.028),
        (-0.08, -0.120, 0.028),
        (-0.16, -0.055, 0.034),
    ]
    axe_mid = [
        (0.24, -0.215, 0.022),
        (0.10, -0.255, 0.020),
        (-0.10, -0.255, 0.020),
        (-0.22, -0.195, 0.022),
    ]
    axe_edge = [
        (0.285, -0.275, 0.003),
        (0.125, -0.340, 0.003),
        (-0.125, -0.340, 0.003),
        (-0.255, -0.255, 0.003),
    ]
    axe_verts = []
    for row in (axe_inner, axe_mid, axe_edge):
        for dy, dz, hx in row:
            axe_verts.append((x - hx, head_y + dy, z + dz))
            axe_verts.append((x + hx, head_y + dy, z + dz))
    axe_faces, axe_mats = [], []
    for band in range(2):
        mat_idx = band
        r0, r1 = band * 8, (band + 1) * 8
        for seg in range(3):
            a, b = r0 + seg * 2, r0 + (seg + 1) * 2
            c, d = r1 + seg * 2, r1 + (seg + 1) * 2
            axe_faces.extend([(a, b, d, c), (a + 1, c + 1, d + 1, b + 1)])
            axe_mats.extend([mat_idx, mat_idx])
        axe_faces.extend(
            [
                (r0, r1, r1 + 1, r0 + 1),
                (r0 + 6, r0 + 7, r1 + 7, r1 + 6),
            ]
        )
        axe_mats.extend([mat_idx, mat_idx])
    for seg in range(3):
        a, b = seg * 2, (seg + 1) * 2
        axe_faces.append((a, a + 1, b + 1, b))
        axe_mats.append(0)
        e0, e1 = 16 + seg * 2, 16 + (seg + 1) * 2
        axe_faces.append((e0, e1, e1 + 1, e0 + 1))
        axe_mats.append(1)
    solid_mesh('Cleaver axe blade', axe_verts, axe_faces, [enamel_mat, edge_mat], axe_mats)
    # Bolted ceramic clamp cheek bridging the chassis to the cleaver blade.
    chamfered_plate(
        'Cleaver clamp plate',
        (x, head_y + 0.01, z - 0.115),
        (0.074, 0.21, 0.095),
        chassis_mat,
        0.012,
    )

    # Angular faceted breaching wedge (+Z) — straight constructed bevels rather than medieval crow-beak.
    wedge_rings = [
        [
            (x - 0.038, head_y + 0.10, z + 0.05),
            (x + 0.038, head_y + 0.10, z + 0.05),
            (x + 0.038, head_y - 0.09, z + 0.05),
            (x - 0.038, head_y - 0.09, z + 0.05),
        ],
        [
            (x - 0.028, head_y + 0.12, z + 0.155),
            (x + 0.028, head_y + 0.12, z + 0.155),
            (x + 0.028, head_y - 0.02, z + 0.155),
            (x - 0.028, head_y - 0.02, z + 0.155),
        ],
        [
            (x - 0.010, head_y + 0.17, z + 0.245),
            (x + 0.010, head_y + 0.17, z + 0.245),
            (x + 0.010, head_y + 0.11, z + 0.245),
            (x - 0.010, head_y + 0.11, z + 0.245),
        ],
    ]
    lofted_quads('Breaching counter-wedge', wedge_rings, edge_mat)


def pickaxe():
    """Miner's methane-seam extraction pick: trussed basalt-alloy haft, split-clamp ceramic head, worn ice pick & wedge."""
    core_mat = material('Fired basalt core', (0.075, 0.098, 0.122), metal=0.12)
    rail_mat = material('Salvaged alloy frame', (0.17, 0.24, 0.29), metal=0.52)
    enamel_mat = material('Miner ceramic clamp', (0.22, 0.33, 0.39), metal=0.22)
    grip_mat = material('Basalt weave wrap', (0.034, 0.048, 0.060))
    iron_mat = material('Worn extraction alloy', (0.18, 0.24, 0.29), metal=0.58)
    tip_mat = material('Scuffed ice-chisel tip', (0.47, 0.60, 0.66), metal=0.74)
    ochre_mat = material('Miner hazard ochre', (0.56, 0.30, 0.068))
    gauge_mat = material('Seam frost marker', (0.14, 0.68, 0.72), emission=0.75)

    # Trussed industrial haft: basalt core sandwiched between bolted alloy side rails (no wood).
    chamfered_plate('Composite haft', (0, -0.245, 0), (0.046, 0.79, 0.058), core_mat, 0.010)
    for side in (-1, 1):
        box('Haft truss rail', (side * 0.028, -0.285, 0), (0.016, 0.66, 0.042), rail_mat)
    box('Hand wrap', (0, 0, 0), (0.084, 0.182, 0.080), grip_mat)
    for y in (-0.062, -0.020, 0.022, 0.064):
        box('Grip clamp', (0, y, 0), (0.090, 0.014, 0.086), rail_mat)
    chamfered_plate('Hex impact butt', (0, 0.162, 0), (0.082, 0.052, 0.082), rail_mat, 0.014)

    # Heavy split-clamp ceramic head housing bolted to the haft top.
    head_y = -0.575
    chamfered_plate('Split-clamp housing', (0, head_y, 0), (0.138, 0.132, 0.110), enamel_mat, 0.018)
    chamfered_plate(
        'Head crown plate', (0, head_y - 0.072, 0), (0.098, 0.034, 0.092), rail_mat, 0.010
    )
    box('Collar reinforcement', (0, head_y + 0.095, 0), (0.082, 0.068, 0.088), rail_mat)
    box('Miner hazard band', (0, head_y + 0.156, 0), (0.072, 0.052, 0.078), ochre_mat)
    for z in (-0.056, 0.056):
        box('Clamp frost gauge', (0, head_y, z), (0.052, 0.024, 0.008), gauge_mat)

    # Leading side (+X): angular stepped ice-cleaving pick with worn bright chisel tip.
    pick_rings = [
        [
            (0.062, head_y - 0.046, 0.040),
            (0.062, head_y + 0.046, 0.040),
            (0.062, head_y + 0.046, -0.040),
            (0.062, head_y - 0.046, -0.040),
        ],
        [
            (0.168, head_y - 0.022, 0.032),
            (0.168, head_y + 0.046, 0.032),
            (0.168, head_y + 0.046, -0.032),
            (0.168, head_y - 0.022, -0.032),
        ],
        [
            (0.268, head_y + 0.022, 0.019),
            (0.268, head_y + 0.068, 0.019),
            (0.268, head_y + 0.068, -0.019),
            (0.268, head_y + 0.022, -0.019),
        ],
    ]
    lofted_quads('Pick spike body', pick_rings, iron_mat)
    tip_rings = [
        pick_rings[-1],
        [
            (0.345, head_y + 0.074, 0.008),
            (0.345, head_y + 0.096, 0.008),
            (0.345, head_y + 0.096, -0.008),
            (0.345, head_y + 0.074, -0.008),
        ],
    ]
    lofted_quads('Worn pick tip', tip_rings, tip_mat)

    # Trailing side (-X): chunky ribbed seam-cracking hammer / pry wedge (no blade).
    chisel_rings = [
        [
            (-0.062, head_y - 0.044, 0.042),
            (-0.062, head_y + 0.044, 0.042),
            (-0.062, head_y + 0.044, -0.042),
            (-0.062, head_y - 0.044, -0.042),
        ],
        [
            (-0.162, head_y - 0.024, 0.046),
            (-0.162, head_y + 0.044, 0.046),
            (-0.162, head_y + 0.044, -0.046),
            (-0.162, head_y - 0.024, -0.046),
        ],
    ]
    lofted_quads('Seam wedge shank', chisel_rings, iron_mat)
    chisel_tip_rings = [
        chisel_rings[-1],
        [
            (-0.242, head_y + 0.018, 0.050),
            (-0.242, head_y + 0.048, 0.050),
            (-0.242, head_y + 0.048, -0.050),
            (-0.242, head_y + 0.018, -0.050),
        ],
    ]
    lofted_quads('Worn wedge face', chisel_tip_rings, tip_mat)


def heavy_shield():
    """Soldier's layered frontline ceramic bulwark: overlapping horizontal armor slabs, no cross."""
    ceramic = material('Frontline glacier ceramic', (0.22, 0.34, 0.41), metal=0.26)
    upper_ceramic = material('Upper brow ceramic', (0.28, 0.41, 0.48), metal=0.30)
    chassis = material('Basalt alloy sub-frame', (0.064, 0.098, 0.130), metal=0.46)
    backing = material('Reinforced shield backing', (0.074, 0.108, 0.138), metal=0.38)
    edge = material('Frosted clamp alloy', (0.40, 0.53, 0.60), metal=0.62)
    ochre = material('Frontline unit ochre', (0.54, 0.25, 0.058))
    amber = material('Frontline amber tally', (0.85, 0.36, 0.06), emission=1.1)
    fabric = material('Basalt weave bindings', (0.046, 0.054, 0.070))

    # Broad angular hexagonal-trapezoid alloy sub-frame (Nivalis/Old Relay geometry, eyes clear top rim).
    cx = 0.075
    frame_outline = [
        (cx - 0.31, 0.37),
        (cx + 0.31, 0.37),
        (cx + 0.39, 0.20),
        (cx + 0.38, -0.28),
        (cx + 0.27, -0.54),
        (cx - 0.27, -0.54),
        (cx - 0.38, -0.28),
        (cx - 0.39, 0.20),
    ]
    prism_plate(
        'Heavy bulwark plate',
        frame_outline,
        front_y=-0.205,
        back_y=-0.145,
        bevel_scale=0.86,
        bevel_y=-0.178,
        mats=[chassis, chassis, backing],
    )

    # Three overlapping stepped ceramic armor slabs (tiered Nivalis plating, zero cross motif).
    upper_slab = [
        (cx - 0.28, 0.35),
        (cx + 0.28, 0.35),
        (cx + 0.34, 0.19),
        (cx + 0.34, 0.08),
        (cx - 0.34, 0.08),
        (cx - 0.34, 0.19),
    ]
    prism_plate(
        'Upper brow slab',
        upper_slab,
        front_y=-0.268,
        back_y=-0.200,
        bevel_scale=0.84,
        bevel_y=-0.232,
        mats=[upper_ceramic, edge, chassis],
    )

    mid_slab = [
        (cx - 0.35, 0.05),
        (cx + 0.35, 0.05),
        (cx + 0.35, -0.25),
        (cx - 0.35, -0.25),
    ]
    prism_plate(
        'Center ceramic slab',
        mid_slab,
        front_y=-0.258,
        back_y=-0.198,
        bevel_scale=0.86,
        bevel_y=-0.226,
        mats=[ceramic, chassis, chassis],
    )

    lower_slab = [
        (cx - 0.33, -0.28),
        (cx + 0.33, -0.28),
        (cx + 0.24, -0.51),
        (cx - 0.24, -0.51),
    ]
    prism_plate(
        'Lower deflector slab',
        lower_slab,
        front_y=-0.246,
        back_y=-0.196,
        bevel_scale=0.84,
        bevel_y=-0.218,
        mats=[ceramic, edge, chassis],
    )

    # Twin angled side-clamp brackets and corner bolts anchoring the ceramic tiers.
    for side in (-1, 1):
        chamfered_plate(
            'Side armor clamp',
            (cx + side * 0.355, -0.215, -0.08),
            (0.075, 0.072, 0.42),
            chassis,
            0.014,
        )
        for sz in (0.24, -0.10, -0.40):
            chamfered_plate(
                'Tier bolt lug', (cx + side * 0.25, -0.255, sz), (0.058, 0.048, 0.048), edge, 0.011
            )

    # Twin short horizontal frontline unit bars on the upper brow (echoing Reinforced Armor markings).
    chamfered_plate('Unit ochre panel', (cx, -0.272, 0.22), (0.26, 0.022, 0.058), ochre, 0.007)
    for sz in (0.17, 0.27):
        box('Unit amber slit', (cx, -0.282, sz), (0.16, 0.012, 0.016), amber)

    # Rear grip frame and forearm loop matching carapace_shield hand/holster clearance.
    forearm_strap(fabric)
    for height in (-0.145, 0.145):
        box('Grip riser', (0, -0.092, height), (0.068, 0.195, 0.056), chassis)
        box('Strap anchor', (0.216 + 0.12 * height, -0.136, height), (0.112, 0.048, 0.060), chassis)
    box('Wrapped hand grip', (0, -0.009, 0), (0.064, 0.060, 0.298), fabric)


def light_shield():
    """Miner's compact hexagonal ceramic baffle shield: 3-point radial alloy clamps, no cross."""
    ceramic = material('Miner slate ceramic', (0.24, 0.34, 0.40), metal=0.30)
    chassis = material('Gunmetal baffle frame', (0.075, 0.108, 0.138), metal=0.48)
    backing = material('Braced baffle backing', (0.068, 0.096, 0.120), metal=0.34)
    clamp_mat = material('Scuffed alloy clamp', (0.42, 0.54, 0.60), metal=0.66)
    ochre = material('Miner hazard ochre', (0.58, 0.31, 0.070))
    fabric = material('Basalt weave bindings', (0.046, 0.054, 0.070))

    # Compact flat-top hexagonal ceramic baffle plate (clearly nimble & distinct from heavy/carapace).
    cx, cz = 0.070, 0.005
    radius = 0.290
    outer_hex = [
        (
            cx + radius * math.cos(math.radians(index * 60)),
            cz + radius * math.sin(math.radians(index * 60)),
        )
        for index in range(6)
    ]
    prism_plate(
        'Hexagonal baffle plate',
        outer_hex,
        front_y=-0.188,
        back_y=-0.125,
        bevel_scale=0.82,
        bevel_y=-0.155,
        mats=[ceramic, chassis, backing],
    )

    # Stepped inner hexagonal core plate mounted on three 120-degree radial clamp struts (zero cross).
    inner_hex = [
        (
            cx + 0.145 * math.cos(math.radians(30 + index * 60)),
            cz + 0.145 * math.sin(math.radians(30 + index * 60)),
        )
        for index in range(6)
    ]
    prism_plate(
        'Inner baffle core',
        inner_hex,
        front_y=-0.225,
        back_y=-0.180,
        bevel_scale=0.74,
        bevel_y=-0.204,
        mats=[chassis, clamp_mat, chassis],
    )

    for angle_deg in (90, 210, 330):
        rad = math.radians(angle_deg)
        sx = cx + 0.185 * math.cos(rad)
        sz = cz + 0.185 * math.sin(rad)
        strut = chamfered_plate(
            'Radial clamp lug', (sx, -0.198, sz), (0.066, 0.042, 0.145), clamp_mat, 0.010
        )
        strut.rotation_euler.y = math.radians(90 - angle_deg)

    # Single asymmetric weathered ochre hazard strip flush along the upper-right hex bevel.
    tab = chamfered_plate(
        'Miner hazard strip', (cx + 0.175, -0.188, cz + 0.105), (0.135, 0.024, 0.042), ochre, 0.006
    )
    tab.rotation_euler.y = math.radians(60)

    # Compact hand grip and inset forearm loop tucked inside the hexagon.
    for height in (-0.135, 0.135):
        box('Grip riser', (0, -0.078, height), (0.058, 0.165, 0.048), chassis)
    box('Wrapped hand grip', (0, -0.009, 0), (0.060, 0.056, 0.276), fabric)
    section = [
        (-0.135, -0.122),
        (-0.105, -0.105),
        (-0.075, -0.055),
        (-0.070, 0.050),
        (-0.040, 0.088),
        (0.030, 0.095),
        (0.075, 0.055),
        (0.092, -0.045),
        (0.125, -0.112),
    ]
    strap_verts = [
        (x + 0.08 * z, y + thickness, z)
        for z, y in section
        for thickness in (0, 0.013)
        for x in (0.155, 0.222)
    ]
    strap_faces = [(0, 2, 3, 1)]
    for index in range(0, len(strap_verts) - 4, 4):
        a, b, c, d = range(index, index + 4)
        strap_faces.extend(
            [(a, b, b + 4, a + 4), (d, c, c + 4, d + 4), (c, a, a + 4, c + 4), (b, d, d + 4, b + 4)]
        )
    end = len(strap_verts) - 4
    strap_faces.append((end, end + 1, end + 3, end + 2))
    solid_mesh('Woven forearm loop', strap_verts, strap_faces, [fabric])
    for height in (-0.125, 0.120):
        box('Strap anchor', (0.188 + 0.08 * height, -0.120, height), (0.085, 0.038, 0.048), chassis)
