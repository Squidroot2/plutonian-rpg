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
            faces.append((base + index, base + following,
                          base + 4 + following, base + 4 + index))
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
    vertices.append((cx, front_y - .014, cz))
    back_cap = len(vertices)
    vertices.append((cx, back_y + .010, cz))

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
        faces.extend([
            (r1 + idx, r1 + nxt, r2 + nxt, r2 + idx),
            (r2 + idx, r2 + nxt, back_cap),
        ])
        colors.extend([1, 2])
    return solid_mesh(name, vertices, faces, mats, colors)


def dagger():
    """Trader's compact ice-cleaver knife: faceted shard blade clamped in split ceramic jaws."""
    blade_mat = material('Cleaved frosted alloy', (.48, .66, .72), metal=.72)
    enamel = material('Glacier ceramic cheek', (.22, .34, .41), metal=.20)
    chassis = material('Graphite clamp chassis', (.068, .102, .135), metal=.44)
    wrap = material('Basalt weave wrap', (.034, .050, .064))
    ochre = material('Caravan ochre tab', (.56, .29, .078))
    crystals = crystal_materials()

    # Angular stepped crystal-cleavage blade profile (no medieval crossguard or leaf blade).
    sections = [
        (-.085, .056, .022),
        (-.165, .070, .024),
        (-.315, .058, .020),
        (-.425, .034, .014),
    ]
    vertices = []
    for y, width, ridge in sections:
        vertices.extend([
            (0, y, ridge), (-width, y, 0), (0, y, -ridge), (width, y, 0),
        ])
    tip = len(vertices)
    vertices.append((0, -.52, 0))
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
    chamfered_plate('Clamp collar', (0, -.092, 0), (.112, .058, .064), chassis, .012)
    for side in (-1, 1):
        jaw = chamfered_plate('Ceramic jaw', (side * .036, -.165, 0),
                              (.042, .148, .052), enamel, .010)
        jaw.rotation_euler.z = side * .12
        box('Clamp fastener', (side * .054, -.105, 0), (.014, .024, .048), ochre)

    # Small recessed crystal sliver nested between the jaws along the blade channel.
    sliver('Tang crystal sliver', (0, -.168, .026), (.038, .085, .024), crystals)
    sliver('Tang crystal underside', (0, -.168, -.026), (.038, .085, .024), crystals)

    # Compact wrapped grip centered at wrist origin and angular chisel heel cap.
    box('Hand wrap', (0, 0, 0), (.074, .148, .068), wrap)
    for y in (-.044, .044):
        box('Grip clamp ring', (0, y, 0), (.080, .016, .074), chassis)
    chamfered_plate('Hex heel cap', (0, .098, 0), (.080, .052, .062), enamel, .014)


def longsword():
    """Soldier's frontline war-blade: ceramic-shrouded alloy blade with angular forward shroud."""
    steel = material('Salvaged Relay blade alloy', (.48, .66, .72), metal=.74)
    enamel = material('Frontline glacier ceramic', (.21, .33, .40), metal=.22)
    chassis = material('Blue graphite chassis', (.064, .098, .130), metal=.44)
    wrap = material('Basalt weave wrap', (.034, .050, .064))
    ochre = material('Frontline ochre enamel', (.52, .24, .058))
    amber = material('Unit amber status bar', (.82, .34, .06), emission=1.1)

    # Broad geometric frontline blade with angular stepped shoulders and clip-chisel point.
    sections = [
        (-.105, .082, .030),
        (-.240, .098, .034),
        (-.640, .086, .030),
        (-.800, .068, .024),
        (-.865, .042, .016),
    ]
    vertices = []
    for y, width, ridge in sections:
        vertices.extend([
            (0, y, ridge), (-width, y, 0), (0, y, -ridge), (width, y, 0),
        ])
    tip = len(vertices)
    vertices.append((0, -.94, 0))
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
    chamfered_plate('Blade chassis spine', (0, -.36, 0), (.054, .46, .052), chassis, .011)
    for side in (-1, 1):
        cheek = chamfered_plate('Ceramic blade shroud', (side * .048, -.215, 0),
                                (.044, .21, .056), enamel, .011)
        cheek.rotation_euler.z = side * -.09
        # Forward-swept angular wrist-deflector fins (no medieval crossguard quillons).
        fin = chamfered_plate('Forward wrist shroud', (side * .096, -.125, 0),
                              (.076, .086, .062), chassis, .012)
        fin.rotation_euler.z = side * -.48
        box('Unit tally stripe', (side * .058, -.225, .028), (.014, .095, .010), ochre)
    # Concentrated warm amber indicator slit embedded along the spine housing.
    for z in (-.027, .027):
        box('Spine amber slit', (0, -.30, z), (.018, .12, .008), amber)

    # Sturdy insulated grip centered at wrist origin and chamfered angular counterweight block.
    box('Hand wrap', (0, 0, 0), (.084, .182, .078), wrap)
    for y in (-.062, -.020, .022, .064):
        box('Grip rib', (0, y, 0), (.090, .014, .084), chassis)
    chamfered_plate('Angular counterweight', (0, .135, 0), (.105, .090, .074), enamel, .016)
    box('Counterweight band', (0, .135, 0), (.110, .024, .078), chassis)


def halberd(grip, hand_spacing):
    """Gelida Guard polearm: Relay-alloy shaft, trapezoidal ceramic cleaver (-Z), breaching wedge (+Z), lance spike (-Y)."""
    shaft_mat = material('Relay alloy pole', (.13, .21, .26), metal=.58)
    wrap_mat = material('Basalt weave wrap', (.036, .052, .064))
    chassis_mat = material('Guard graphite housing', (.070, .108, .142), metal=.46)
    enamel_mat = material('Gelida ceramic plate', (.23, .35, .42), metal=.24)
    edge_mat = material('Frosted cutting alloy', (.50, .68, .74), metal=.78)
    ochre_mat = material('Guard ochre plate', (.54, .25, .056))
    amber_mat = material('Guard amber bar', (.85, .36, .06), emission=1.2)

    x, rear, z = grip

    # Octagonal salvaged-Relay alloy shaft with expansion collars and hexagonal butt-shoe.
    shaft = cone('Octagonal polearm shaft', (x, rear - .68, z), .036, 1.84, shaft_mat, top=.034)
    shaft.rotation_euler.x = math.pi / 2
    box('Rear hand wrap', (x, rear, z), (.094, .20, .088), wrap_mat)
    box('Forward hand wrap', (x, rear - hand_spacing, z), (.094, .20, .088), wrap_mat)
    for y_collar in (rear - .58, rear - 1.02):
        collar = cone('Shaft collar', (x, y_collar, z), .046, .065, chassis_mat, top=.046)
        collar.rotation_euler.x = math.pi / 2
    chamfered_plate('Butt counterweight', (x, rear + .22, z), (.094, .115, .094), chassis_mat, .016)
    butt = cone('Hex butt shoe', (x, rear + .31, z), .042, .090, enamel_mat, top=.016)
    butt.rotation_euler.x = -math.pi / 2

    # Bolted angular ceramic-and-graphite polearm chassis head (Old Relay / Gelida framing).
    head_y = rear - 1.50
    chamfered_plate('Head chassis', (x, head_y, z), (.106, .34, .124), chassis_mat, .018)
    for side in (-1, 1):
        chamfered_plate('Chassis side panel', (x + side * .050, head_y + .02, z),
                        (.024, .25, .088), enamel_mat, .009)
        box('Chassis rail', (x + side * .044, head_y + .28, z), (.020, .28, .052), chassis_mat)
        box('Guard ochre tab', (x + side * .062, head_y + .08, z), (.008, .078, .048), ochre_mat)
        box('Guard amber bar', (x + side * .063, head_y - .04, z), (.008, .095, .020), amber_mat)

    # Stepped hexagonal/faceted thrusting lance spike emerging from a flared ceramic collar.
    muzzle = cone('Spike collar', (x, head_y - .18, z), .058, .080, enamel_mat, top=.044)
    muzzle.rotation_euler.x = math.pi / 2
    spike_verts = []
    for y, hw, hz in [(head_y - .20, .036, .054), (head_y - .33, .026, .040),
                      (head_y - .41, .016, .024)]:
        spike_verts.extend([
            (x + hw, y, z), (x, y, z + hz), (x - hw, y, z), (x, y, z - hz),
        ])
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
        (.15, -.055, .034),
        (.05, -.120, .028),
        (-.08, -.120, .028),
        (-.16, -.055, .034),
    ]
    axe_mid = [
        (.24, -.215, .022),
        (.10, -.255, .020),
        (-.10, -.255, .020),
        (-.22, -.195, .022),
    ]
    axe_edge = [
        (.285, -.275, .003),
        (.125, -.340, .003),
        (-.125, -.340, .003),
        (-.255, -.255, .003),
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
        axe_faces.extend([
            (r0, r1, r1 + 1, r0 + 1),
            (r0 + 6, r0 + 7, r1 + 7, r1 + 6),
        ])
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
    chamfered_plate('Cleaver clamp plate', (x, head_y + .01, z - .115),
                    (.074, .21, .095), chassis_mat, .012)

    # Angular faceted breaching wedge (+Z) — straight constructed bevels rather than medieval crow-beak.
    wedge_rings = [
        [(x - .038, head_y + .10, z + .05), (x + .038, head_y + .10, z + .05),
         (x + .038, head_y - .09, z + .05), (x - .038, head_y - .09, z + .05)],
        [(x - .028, head_y + .12, z + .155), (x + .028, head_y + .12, z + .155),
         (x + .028, head_y - .02, z + .155), (x - .028, head_y - .02, z + .155)],
        [(x - .010, head_y + .17, z + .245), (x + .010, head_y + .17, z + .245),
         (x + .010, head_y + .11, z + .245), (x - .010, head_y + .11, z + .245)],
    ]
    lofted_quads('Breaching counter-wedge', wedge_rings, edge_mat)


def pickaxe():
    """Miner's methane-seam extraction pick: trussed basalt-alloy haft, split-clamp ceramic head, worn ice pick & wedge."""
    core_mat = material('Fired basalt core', (.075, .098, .122), metal=.12)
    rail_mat = material('Salvaged alloy frame', (.17, .24, .29), metal=.52)
    enamel_mat = material('Miner ceramic clamp', (.22, .33, .39), metal=.22)
    grip_mat = material('Basalt weave wrap', (.034, .048, .060))
    iron_mat = material('Worn extraction alloy', (.18, .24, .29), metal=.58)
    tip_mat = material('Scuffed ice-chisel tip', (.47, .60, .66), metal=.74)
    ochre_mat = material('Miner hazard ochre', (.56, .30, .068))
    gauge_mat = material('Seam frost marker', (.14, .68, .72), emission=.75)

    # Trussed industrial haft: basalt core sandwiched between bolted alloy side rails (no wood).
    chamfered_plate('Composite haft', (0, -.245, 0), (.046, .79, .058), core_mat, .010)
    for side in (-1, 1):
        box('Haft truss rail', (side * .028, -.285, 0), (.016, .66, .042), rail_mat)
    box('Hand wrap', (0, 0, 0), (.084, .182, .080), grip_mat)
    for y in (-.062, -.020, .022, .064):
        box('Grip clamp', (0, y, 0), (.090, .014, .086), rail_mat)
    chamfered_plate('Hex impact butt', (0, .162, 0), (.082, .052, .082), rail_mat, .014)

    # Heavy split-clamp ceramic head housing bolted to the haft top.
    head_y = -.575
    chamfered_plate('Split-clamp housing', (0, head_y, 0), (.138, .132, .110), enamel_mat, .018)
    chamfered_plate('Head crown plate', (0, head_y - .072, 0), (.098, .034, .092), rail_mat, .010)
    box('Collar reinforcement', (0, head_y + .095, 0), (.082, .068, .088), rail_mat)
    box('Miner hazard band', (0, head_y + .156, 0), (.072, .052, .078), ochre_mat)
    for z in (-.056, .056):
        box('Clamp frost gauge', (0, head_y, z), (.052, .024, .008), gauge_mat)

    # Leading side (+X): angular stepped ice-cleaving pick with worn bright chisel tip.
    pick_rings = [
        [(.062, head_y - .046, .040), (.062, head_y + .046, .040),
         (.062, head_y + .046, -.040), (.062, head_y - .046, -.040)],
        [(.168, head_y - .022, .032), (.168, head_y + .046, .032),
         (.168, head_y + .046, -.032), (.168, head_y - .022, -.032)],
        [(.268, head_y + .022, .019), (.268, head_y + .068, .019),
         (.268, head_y + .068, -.019), (.268, head_y + .022, -.019)],
    ]
    lofted_quads('Pick spike body', pick_rings, iron_mat)
    tip_rings = [
        pick_rings[-1],
        [(.345, head_y + .074, .008), (.345, head_y + .096, .008),
         (.345, head_y + .096, -.008), (.345, head_y + .074, -.008)],
    ]
    lofted_quads('Worn pick tip', tip_rings, tip_mat)

    # Trailing side (-X): chunky ribbed seam-cracking hammer / pry wedge (no blade).
    chisel_rings = [
        [(-.062, head_y - .044, .042), (-.062, head_y + .044, .042),
         (-.062, head_y + .044, -.042), (-.062, head_y - .044, -.042)],
        [(-.162, head_y - .024, .046), (-.162, head_y + .044, .046),
         (-.162, head_y + .044, -.046), (-.162, head_y - .024, -.046)],
    ]
    lofted_quads('Seam wedge shank', chisel_rings, iron_mat)
    chisel_tip_rings = [
        chisel_rings[-1],
        [(-.242, head_y + .018, .050), (-.242, head_y + .048, .050),
         (-.242, head_y + .048, -.050), (-.242, head_y + .018, -.050)],
    ]
    lofted_quads('Worn wedge face', chisel_tip_rings, tip_mat)


def heavy_shield():
    """Soldier's layered frontline ceramic bulwark: overlapping horizontal armor slabs, no cross."""
    ceramic = material('Frontline glacier ceramic', (.22, .34, .41), metal=.26)
    upper_ceramic = material('Upper brow ceramic', (.28, .41, .48), metal=.30)
    chassis = material('Basalt alloy sub-frame', (.064, .098, .130), metal=.46)
    backing = material('Reinforced shield backing', (.074, .108, .138), metal=.38)
    edge = material('Frosted clamp alloy', (.40, .53, .60), metal=.62)
    ochre = material('Frontline unit ochre', (.54, .25, .058))
    amber = material('Frontline amber tally', (.85, .36, .06), emission=1.1)
    fabric = material('Basalt weave bindings', (.046, .054, .070))

    # Broad angular hexagonal-trapezoid alloy sub-frame (Nivalis/Old Relay geometry, eyes clear top rim).
    cx = .075
    frame_outline = [
        (cx - .31, .37), (cx + .31, .37),
        (cx + .39, .20), (cx + .38, -.28),
        (cx + .27, -.54), (cx - .27, -.54),
        (cx - .38, -.28), (cx - .39, .20),
    ]
    prism_plate('Heavy bulwark plate', frame_outline,
                front_y=-.205, back_y=-.145, bevel_scale=.86, bevel_y=-.178,
                mats=[chassis, chassis, backing])

    # Three overlapping stepped ceramic armor slabs (tiered Nivalis plating, zero cross motif).
    upper_slab = [
        (cx - .28, .35), (cx + .28, .35),
        (cx + .34, .19), (cx + .34, .08),
        (cx - .34, .08), (cx - .34, .19),
    ]
    prism_plate('Upper brow slab', upper_slab,
                front_y=-.268, back_y=-.200, bevel_scale=.84, bevel_y=-.232,
                mats=[upper_ceramic, edge, chassis])

    mid_slab = [
        (cx - .35, .05), (cx + .35, .05),
        (cx + .35, -.25), (cx - .35, -.25),
    ]
    prism_plate('Center ceramic slab', mid_slab,
                front_y=-.258, back_y=-.198, bevel_scale=.86, bevel_y=-.226,
                mats=[ceramic, chassis, chassis])

    lower_slab = [
        (cx - .33, -.28), (cx + .33, -.28),
        (cx + .24, -.51), (cx - .24, -.51),
    ]
    prism_plate('Lower deflector slab', lower_slab,
                front_y=-.246, back_y=-.196, bevel_scale=.84, bevel_y=-.218,
                mats=[ceramic, edge, chassis])

    # Twin angled side-clamp brackets and corner bolts anchoring the ceramic tiers.
    for side in (-1, 1):
        chamfered_plate('Side armor clamp', (cx + side * .355, -.215, -.08),
                        (.075, .072, .42), chassis, .014)
        for sz in (.24, -.10, -.40):
            chamfered_plate('Tier bolt lug', (cx + side * .25, -.255, sz),
                            (.058, .048, .048), edge, .011)

    # Twin short horizontal frontline unit bars on the upper brow (echoing Reinforced Armor markings).
    chamfered_plate('Unit ochre panel', (cx, -.272, .22), (.26, .022, .058), ochre, .007)
    for sz in (.17, .27):
        box('Unit amber slit', (cx, -.282, sz), (.16, .012, .016), amber)

    # Rear grip frame and forearm loop matching carapace_shield hand/holster clearance.
    forearm_strap(fabric)
    for height in (-.145, .145):
        box('Grip riser', (0, -.092, height), (.068, .195, .056), chassis)
        box('Strap anchor', (.216 + .12 * height, -.136, height), (.112, .048, .060), chassis)
    box('Wrapped hand grip', (0, -.009, 0), (.064, .060, .298), fabric)


def light_shield():
    """Miner's compact hexagonal ceramic baffle shield: 3-point radial alloy clamps, no cross."""
    ceramic = material('Miner slate ceramic', (.24, .34, .40), metal=.30)
    chassis = material('Gunmetal baffle frame', (.075, .108, .138), metal=.48)
    backing = material('Braced baffle backing', (.068, .096, .120), metal=.34)
    clamp_mat = material('Scuffed alloy clamp', (.42, .54, .60), metal=.66)
    ochre = material('Miner hazard ochre', (.58, .31, .070))
    fabric = material('Basalt weave bindings', (.046, .054, .070))

    # Compact flat-top hexagonal ceramic baffle plate (clearly nimble & distinct from heavy/carapace).
    cx, cz = .070, .005
    radius = .290
    outer_hex = [
        (cx + radius * math.cos(math.radians(index * 60)),
         cz + radius * math.sin(math.radians(index * 60)))
        for index in range(6)
    ]
    prism_plate('Hexagonal baffle plate', outer_hex,
                front_y=-.188, back_y=-.125, bevel_scale=.82, bevel_y=-.155,
                mats=[ceramic, chassis, backing])

    # Stepped inner hexagonal core plate mounted on three 120-degree radial clamp struts (zero cross).
    inner_hex = [
        (cx + .145 * math.cos(math.radians(30 + index * 60)),
         cz + .145 * math.sin(math.radians(30 + index * 60)))
        for index in range(6)
    ]
    prism_plate('Inner baffle core', inner_hex,
                front_y=-.225, back_y=-.180, bevel_scale=.74, bevel_y=-.204,
                mats=[chassis, clamp_mat, chassis])

    for angle_deg in (90, 210, 330):
        rad = math.radians(angle_deg)
        sx = cx + .185 * math.cos(rad)
        sz = cz + .185 * math.sin(rad)
        strut = chamfered_plate('Radial clamp lug', (sx, -.198, sz),
                                (.066, .042, .145), clamp_mat, .010)
        strut.rotation_euler.y = math.radians(90 - angle_deg)

    # Single asymmetric weathered ochre hazard strip flush along the upper-right hex bevel.
    tab = chamfered_plate('Miner hazard strip', (cx + .175, -.188, cz + .105),
                          (.135, .024, .042), ochre, .006)
    tab.rotation_euler.y = math.radians(60)

    # Compact hand grip and inset forearm loop tucked inside the hexagon.
    for height in (-.135, .135):
        box('Grip riser', (0, -.078, height), (.058, .165, .048), chassis)
    box('Wrapped hand grip', (0, -.009, 0), (.060, .056, .276), fabric)
    section = [(-.135, -.122), (-.105, -.105), (-.075, -.055), (-.070, .050),
               (-.040, .088), (.030, .095), (.075, .055), (.092, -.045), (.125, -.112)]
    strap_verts = [(x + .08 * z, y + thickness, z)
                   for z, y in section for thickness in (0, .013) for x in (.155, .222)]
    strap_faces = [(0, 2, 3, 1)]
    for index in range(0, len(strap_verts) - 4, 4):
        a, b, c, d = range(index, index + 4)
        strap_faces.extend([(a, b, b + 4, a + 4), (d, c, c + 4, d + 4),
                            (c, a, a + 4, c + 4), (b, d, d + 4, b + 4)])
    end = len(strap_verts) - 4
    strap_faces.append((end, end + 1, end + 3, end + 2))
    solid_mesh('Woven forearm loop', strap_verts, strap_faces, [fabric])
    for height in (-.125, .120):
        box('Strap anchor', (.188 + .08 * height, -.120, height), (.085, .038, .048), chassis)
