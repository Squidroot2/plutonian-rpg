"""Procedural Blender art for the backgrounds roster weapons and shields."""

import math

import bmesh
import bpy
from mathutils import Vector

from asset_helpers import box, cone, ico, material
from carapace_shield import forearm_strap
from musket import chamfered_plate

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


def diamond_blade(name, sections, tip_y, mat):
    """Build a double-edged diamond-section blade extending along -Y."""
    vertices = []
    for y, width, ridge in sections:
        vertices.extend([
            (0, y, ridge), (-width, y, 0), (0, y, -ridge), (width, y, 0),
        ])
    tip = len(vertices)
    vertices.append((0, tip_y, 0))
    faces = [(3, 2, 1, 0)]
    for ring in range(len(sections) - 1):
        base = ring * 4
        for index in range(4):
            following = (index + 1) % 4
            faces.append((base + index, base + following,
                          base + 4 + following, base + 4 + index))
    last = (len(sections) - 1) * 4
    faces.extend((last + index, last + (index + 1) % 4, tip) for index in range(4))
    return solid_mesh(name, vertices, faces, [mat])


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


def dagger():
    """Trader's compact dirk: sleek faceted stiletto blade, swept bolster, warm collar rings."""
    steel = material('Frosted dirk alloy', (.48, .64, .70), metal=.74)
    spine = material('Dark slate ricasso', (.10, .15, .20), metal=.48)
    hilt = material('Blue graphite bolster', (.065, .098, .13), metal=.42)
    wrap = material('Basalt grip wrap', (.036, .052, .068))
    ochre = material('Trader brushed ochre', (.58, .31, .085), metal=.45)

    diamond_blade(
        'Dagger blade',
        [(-.090, .064, .023), (-.28, .052, .020), (-.40, .032, .015)],
        -.50,
        steel,
    )
    # Dark raised ricasso spine gives crisp two-tone contrast on a small blade.
    chamfered_plate('Ricasso spine', (0, -.185, 0), (.042, .18, .042), spine, .010)

    # Compact forward-canting bolster guard rather than a wide crossguard.
    chamfered_plate('Bolster core', (0, -.086, 0), (.125, .046, .062), hilt, .010)
    for side in (-1, 1):
        wing = chamfered_plate('Bolster wing', (side * .068, -.100, 0),
                               (.054, .036, .046), hilt, .009)
        wing.rotation_euler.z = side * -.36
    box('Trader bolster band', (0, -.086, 0), (.088, .020, .068), ochre)

    # Compact wrapped grip centered at wrist origin.
    box('Hand wrap', (0, 0, 0), (.072, .142, .068), wrap)
    for y in (-.046, .046):
        box('Grip collar', (0, y, 0), (.080, .018, .076), ochre)
    chamfered_plate('Wedge pommel', (0, .094, 0), (.072, .050, .060), hilt, .014)


def longsword():
    """Soldier's heavy service blade: broad tapered steel, armored fuller, wide stepped quillons."""
    steel = material('Cold forged steel', (.48, .64, .70), metal=.76)
    fuller = material('Graphite blade spine', (.085, .125, .165), metal=.48)
    guard = material('Nivalis guard plate', (.19, .29, .35), metal=.42)
    frame = material('Basalt guard frame', (.062, .095, .128), metal=.40)
    wrap = material('Basalt grip wrap', (.034, .050, .064))
    ochre = material('Barracks ochre enamel', (.52, .24, .058), metal=.20)

    diamond_blade(
        'Longsword blade',
        [(-.125, .090, .033), (-.52, .078, .029), (-.76, .062, .023), (-.83, .042, .017)],
        -.92,
        steel,
    )
    # Stepped central spine reinforces the long blade and catches dark-lighting separation.
    chamfered_plate('Blade fuller spine', (0, -.40, 0), (.042, .54, .046), fuller, .011)
    chamfered_plate('Ricasso collar', (0, -.155, 0), (.104, .080, .052), guard, .012)

    # Wide military crossguard with faceted, slightly swept quillon blocks.
    chamfered_plate('Crossguard core', (0, -.105, 0), (.155, .064, .082), frame, .013)
    for side in (-1, 1):
        quillon = chamfered_plate('Crossguard quillon', (side * .128, -.116, 0),
                                  (.124, .046, .064), guard, .011)
        quillon.rotation_euler.z = side * -.18
        chamfered_plate('Quillon tip', (side * .186, -.126, 0),
                        (.036, .056, .068), frame, .009)
    box('Barracks guard band', (0, -.105, 0), (.076, .070, .086), ochre)

    # Sturdy grip centered at wrist origin with ribbed bands and heavy counterweight pommel.
    box('Hand wrap', (0, 0, 0), (.084, .178, .078), wrap)
    for y in (-.058, -.018, .022, .062):
        box('Grip band', (0, y, 0), (.090, .014, .084), frame)
    chamfered_plate('Pommel neck', (0, .106, 0), (.068, .036, .062), guard, .009)
    ico('Counterweight pommel', (0, .148, 0), (.070, .048, .060), guard, 2)
    box('Pommel ring', (0, .148, 0), (.044, .054, .066), ochre)


def halberd(grip, hand_spacing):
    """Guard's two-handed polearm: alloy shaft, bearded axe head (-Z), fluke (+Z), thrust spike (-Y)."""
    shaft_mat = material('Guard alloy shaft', (.13, .21, .26), metal=.58)
    wrap_mat = material('Insulated shaft wrap', (.036, .052, .064))
    socket_mat = material('Forged socket frame', (.080, .120, .155), metal=.48)
    body_mat = material('Tempered head plate', (.26, .38, .44), metal=.62)
    edge_mat = material('Frosted cutting edge', (.49, .66, .72), metal=.78)
    ochre_mat = material('Guard ochre enamel', (.54, .25, .056), metal=.18)
    amber_mat = material('Guard amber slit', (.82, .34, .06), emission=1.1)

    x, rear, z = grip

    # Long octagonal alloy shaft matching field_spear / trident grip positions.
    shaft = cone('Octagonal polearm shaft', (x, rear - .68, z), .036, 1.84, shaft_mat, top=.034)
    shaft.rotation_euler.x = math.pi / 2
    box('Rear hand wrap', (x, rear, z), (.094, .20, .088), wrap_mat)
    box('Forward hand wrap', (x, rear - hand_spacing, z), (.094, .20, .088), wrap_mat)
    # Heavy counter-balanced butt spike/cap behind rear grip.
    chamfered_plate('Butt collar', (x, rear + .21, z), (.092, .090, .092), socket_mat, .014)
    butt = cone('Butt ferrule', (x, rear + .295, z), .044, .11, body_mat, top=.012)
    butt.rotation_euler.x = -math.pi / 2

    # Reinforced socket collar and side langet straps clasping the shaft.
    head_y = rear - 1.54
    chamfered_plate('Head socket', (x, head_y, z), (.098, .28, .112), socket_mat, .016)
    for side in (-1, 1):
        box('Shaft langet', (x + side * .042, head_y + .26, z), (.018, .34, .048), socket_mat)
        for dy in (.18, .32):
            box('Langet rivet', (x + side * .052, head_y + dy, z), (.012, .022, .022), edge_mat)
        box('Guard collar band', (x + side * .051, head_y + .06, z), (.008, .085, .068), ochre_mat)
        box('Guard indicator', (x + side * .053, head_y - .04, z), (.008, .055, .022), amber_mat)

    # Top thrusting diamond spike extending to rear - 1.97 (matching spear reach).
    spike_verts = []
    for y, hw, hz in [(head_y - .11, .034, .052), (head_y - .26, .024, .038),
                      (head_y - .35, .016, .024)]:
        spike_verts.extend([
            (x + hw, y, z), (x, y, z + hz), (x - hw, y, z), (x, y, z - hz),
        ])
    tip_idx = len(spike_verts)
    spike_verts.append((x, rear - 1.97, z))
    spike_faces = [(3, 2, 1, 0)]
    for ring in range(2):
        base = ring * 4
        for idx in range(4):
            nxt = (idx + 1) % 4
            spike_faces.append((base + idx, base + nxt, base + 4 + nxt, base + 4 + idx))
    spike_faces.extend((8 + idx, 8 + (idx + 1) % 4, tip_idx) for idx in range(4))
    solid_mesh('Thrusting spike', spike_verts, spike_faces, [edge_mat])

    # Bearded axe head extending downward (-Z) with distinct tempered body & bright edge.
    # Profile vertices in (y_offset_from_head_y, z_offset_from_z) with thickness along X.
    axe_inner = [
        (.11, -.045, .032),
        (.04, -.12, .024),
        (-.08, -.12, .024),
        (-.13, -.045, .032),
    ]
    axe_mid = [
        (.21, -.19, .019),
        (.09, -.26, .018),
        (-.07, -.26, .018),
        (-.18, -.18, .019),
    ]
    axe_edge = [
        (.255, -.245, .003),
        (.11, -.335, .003),
        (-.085, -.335, .003),
        (-.225, -.235, .003),
    ]
    axe_verts = []
    for row in (axe_inner, axe_mid, axe_edge):
        for dy, dz, hx in row:
            axe_verts.append((x - hx, head_y + dy, z + dz))
            axe_verts.append((x + hx, head_y + dy, z + dz))
    # Build side faces, top/bottom cheeks, and edge bevels with material indices (0=body, 1=edge).
    axe_faces, axe_mats = [], []
    for band in range(2):
        mat_idx = band
        r0, r1 = band * 8, (band + 1) * 8
        for seg in range(3):
            a, b = r0 + seg * 2, r0 + (seg + 1) * 2
            c, d = r1 + seg * 2, r1 + (seg + 1) * 2
            # Left (-X) and right (+X) cheek faces.
            axe_faces.extend([(a, b, d, c), (a + 1, c + 1, d + 1, b + 1)])
            axe_mats.extend([mat_idx, mat_idx])
        # Front and back edge caps of each band.
        axe_faces.extend([
            (r0, r1, r1 + 1, r0 + 1),
            (r0 + 6, r0 + 7, r1 + 7, r1 + 6),
        ])
        axe_mats.extend([mat_idx, mat_idx])
    # Close inner root and outer sharp edge.
    for seg in range(3):
        a, b = seg * 2, (seg + 1) * 2
        axe_faces.append((a, a + 1, b + 1, b))
        axe_mats.append(0)
        e0, e1 = 16 + seg * 2, 16 + (seg + 1) * 2
        axe_faces.append((e0, e1, e1 + 1, e0 + 1))
        axe_mats.append(1)
    solid_mesh('Bearded axe blade', axe_verts, axe_faces, [body_mat, edge_mat], axe_mats)

    # Rear armor-piercing fluke/beak pointing upward (+Z) and slightly swept back (+Y).
    fluke_rings = [
        [(x - .034, head_y + .08, z + .04), (x + .034, head_y + .08, z + .04),
         (x + .034, head_y - .07, z + .04), (x - .034, head_y - .07, z + .04)],
        [(x - .026, head_y + .11, z + .15), (x + .026, head_y + .11, z + .15),
         (x + .026, head_y - .01, z + .15), (x - .026, head_y - .01, z + .15)],
        [(x - .013, head_y + .17, z + .23), (x + .013, head_y + .17, z + .23),
         (x + .013, head_y + .09, z + .23), (x - .013, head_y + .09, z + .23)],
        [(x - .004, head_y + .23, z + .265), (x + .004, head_y + .23, z + .265),
         (x + .004, head_y + .20, z + .25), (x - .004, head_y + .20, z + .25)],
    ]
    lofted_quads('Armor-piercing fluke', fluke_rings, body_mat)


def pickaxe():
    """Miner's heavy extraction tool: composite basalt haft, collared eye, curved pick (+X) and chisel (-X)."""
    haft_mat = material('Reinforced basalt haft', (.105, .135, .165), metal=.18)
    grip_mat = material('Insulated miner grip', (.034, .048, .060))
    iron_mat = material('Worn forged iron', (.18, .235, .28), metal=.56)
    tip_mat = material('Scuffed steel working tip', (.44, .55, .60), metal=.72)
    collar_mat = material('Socket clamp alloy', (.078, .112, .142), metal=.44)
    ochre_mat = material('Miner safety ochre', (.54, .29, .068))

    # Industrial composite haft extending from butt bumper (+0.16) to eye cap (-0.65).
    chamfered_plate('Composite haft', (0, -.245, 0), (.058, .79, .068), haft_mat, .013)
    box('Hand wrap', (0, 0, 0), (.082, .178, .080), grip_mat)
    for y in (-.062, -.020, .022, .064):
        box('Grip tread', (0, y, 0), (.088, .014, .086), collar_mat)
    chamfered_plate('Butt bumper', (0, .158, 0), (.074, .046, .080), collar_mat, .011)

    # Heavy bolted socket eye and industrial safety band just below the head.
    head_y = -.575
    chamfered_plate('Eye collar', (0, head_y, 0), (.125, .122, .102), iron_mat, .017)
    chamfered_plate('Eye wedge cap', (0, head_y - .068, 0), (.082, .030, .078), collar_mat, .009)
    box('Haft reinforcement sleeve', (0, head_y + .092, 0), (.078, .068, .084), collar_mat)
    box('Miner safety band', (0, head_y + .152, 0), (.068, .052, .076), ochre_mat)

    # Leading side (+X): curved four-sided mining pick tapering to a worn steel point.
    pick_rings = [
        [(.056, head_y - .044, .038), (.056, head_y + .044, .038),
         (.056, head_y + .044, -.038), (.056, head_y - .044, -.038)],
        [(.160, head_y - .024, .030), (.160, head_y + .048, .030),
         (.160, head_y + .048, -.030), (.160, head_y - .024, -.030)],
        [(.260, head_y + .020, .018), (.260, head_y + .068, .018),
         (.260, head_y + .068, -.018), (.260, head_y + .020, -.018)],
    ]
    lofted_quads('Pick spike body', pick_rings, iron_mat)
    tip_rings = [
        pick_rings[-1],
        [(.335, head_y + .072, .008), (.335, head_y + .094, .008),
         (.335, head_y + .094, -.008), (.335, head_y + .072, -.008)],
    ]
    lofted_quads('Worn pick tip', tip_rings, tip_mat)

    # Trailing side (-X): stout pry-chisel / rock-breaker wedge (no cutting blade).
    chisel_rings = [
        [(-.056, head_y - .042, .038), (-.056, head_y + .042, .038),
         (-.056, head_y + .042, -.038), (-.056, head_y - .042, -.038)],
        [(-.156, head_y - .020, .042), (-.156, head_y + .044, .042),
         (-.156, head_y + .044, -.042), (-.156, head_y - .020, -.042)],
    ]
    lofted_quads('Chisel shank', chisel_rings, iron_mat)
    chisel_tip_rings = [
        chisel_rings[-1],
        [(-.240, head_y + .024, .046), (-.240, head_y + .050, .046),
         (-.240, head_y + .050, -.046), (-.240, head_y + .024, -.046)],
    ]
    lofted_quads('Worn chisel edge', chisel_tip_rings, tip_mat)


def shield_plate(name, outline, center_x, center_z, front_y, rim_y, back_y, mats):
    """Build a faceted convex shield plate from a clockwise (x, z) outline."""
    count = len(outline)
    vertices = []
    # Inner bevel ring, outer front face, outer rim edge, inner back face.
    for scale, depth in [(.42, front_y), (.84, (front_y + rim_y) / 2), (1.0, rim_y), (1.0, back_y)]:
        for x, z in outline:
            vertices.append((
                center_x + (x - center_x) * scale,
                depth,
                center_z + (z - center_z) * scale,
            ))
    front_cap = len(vertices)
    vertices.append((center_x, front_y - .022, center_z))
    back_cap = len(vertices)
    vertices.append((center_x, back_y + .018, center_z))

    faces, colors = [], []
    for index in range(count):
        nxt = (index + 1) % count
        # Center apex cap (material 0: main face).
        faces.append((index, front_cap, nxt))
        colors.append(0)
        # Mid face (material 0) and outer bevel flange (material 1: rim).
        for ring, mat_index in ((0, 0), (1, 1)):
            inner, outer = ring * count, (ring + 1) * count
            faces.append((outer + index, inner + index, inner + nxt, outer + nxt))
            colors.append(mat_index)
        # Perimeter thickness edge (material 1) and back face (material 2).
        outer, back = 2 * count, 3 * count
        faces.extend([
            (outer + index, outer + nxt, back + nxt, back + index),
            (back + index, back + nxt, back_cap),
        ])
        colors.extend([1, 2])
    return solid_mesh(name, vertices, faces, mats, colors)


def heavy_shield():
    """Soldier's tall faceted bulwark plate: heavy armored rim, raised prow rib, barracks stripe."""
    plate = material('Heavy Nivalis armor plate', (.20, .31, .38), metal=.55)
    rim = material('Basalt armored rim', (.065, .098, .130), metal=.44)
    backing = material('Reinforced plate backing', (.075, .108, .138), metal=.38)
    edge = material('Frosted armor trim', (.38, .50, .56), metal=.64)
    ochre = material('Barracks ochre chevron', (.54, .25, .058), metal=.18)
    fabric = material('Basalt weave bindings', (.046, .054, .070))

    # Tall angular coffin/tower silhouette positioned so eyes clear the top rim in raised guard.
    center_x, center_z = .075, -.085
    outline = [
        (-.26, .38), (.075, .41), (.41, .38),
        (.47, .18), (.45, -.22), (.34, -.51),
        (.075, -.57), (-.19, -.51), (-.30, -.22), (-.32, .18),
    ]
    shield_plate('Heavy bulwark plate', outline, center_x, center_z,
                 front_y=-.255, rim_y=-.192, back_y=-.145, mats=[plate, rim, backing])

    # Central vertical armored prow rib & horizontal brace bar for unmistakable fortress read.
    chamfered_plate('Central prow rib', (center_x, -.268, center_z),
                    (.125, .062, .72), rim, .016)
    chamfered_plate('Horizontal cross brace', (center_x, -.255, .04),
                    (.60, .052, .095), rim, .014)
    # Concentrating warm Barracks ochre stripe on the upper prow plate.
    chamfered_plate('Barracks unit stripe', (center_x, -.296, .06),
                    (.074, .018, .36), ochre, .006)
    # Corner armor fasteners catch sky highlights in Nivalis lighting.
    for sx, sz in [(-.20, .27), (.35, .27), (-.18, -.37), (.33, -.37)]:
        chamfered_plate('Armor bolt boss', (sx, -.235, sz), (.062, .042, .062), edge, .012)

    # Rear grip frame and forearm loop matching carapace_shield hand/holster clearance.
    forearm_strap(fabric)
    for height in (-.145, .145):
        box('Grip riser', (0, -.092, height), (.068, .195, .056), rim)
        box('Strap anchor', (.216 + .12 * height, -.136, height), (.112, .048, .060), rim)
    box('Wrapped hand grip', (0, -.009, 0), (.064, .060, .298), fabric)


def light_shield():
    """Miner's compact octagonal deflector buckler: bolted boss, cross-frame, hazard tab."""
    plate = material('Miner slate plate', (.22, .31, .36), metal=.42)
    rim = material('Gunmetal deflector rim', (.078, .112, .142), metal=.48)
    backing = material('Braced buckler backing', (.070, .098, .122), metal=.34)
    boss_mat = material('Worn steel dome boss', (.40, .51, .57), metal=.68)
    ochre = material('Miner hazard ochre', (.56, .30, .070))
    fabric = material('Basalt weave bindings', (.046, .054, .070))

    # Compact octagonal buckler shifted slightly +X so it covers hand + wrist cleanly.
    center_x, center_z = .070, .005
    radius = .285
    outline = []
    for index in range(8):
        angle = math.radians(22.5 + index * 45)
        outline.append((
            center_x + radius * math.cos(angle),
            center_z + radius * math.sin(angle),
        ))
    shield_plate('Octagonal buckler plate', outline, center_x, center_z,
                 front_y=-.192, rim_y=-.155, back_y=-.125, mats=[plate, rim, backing])

    # Cross-straps and prominent central bolted rock-deflector boss.
    chamfered_plate('Horizontal deflector bar', (center_x, -.195, center_z),
                    (.46, .034, .062), rim, .010)
    chamfered_plate('Vertical deflector bar', (center_x, -.195, center_z),
                    (.062, .034, .46), rim, .010)
    boss = cone('Central deflector boss', (center_x, -.215, center_z), .118, .064, boss_mat, top=.048)
    boss.rotation_euler.x = math.pi / 2
    # Weathered ochre identification bar across the upper rim segment.
    chamfered_plate('Miner hazard bar', (center_x, -.192, center_z + .185),
                    (.175, .024, .052), ochre, .007)
    for angle_deg in (45, 135, 225, 315):
        rad = math.radians(angle_deg)
        bx = center_x + .20 * math.cos(rad)
        bz = center_z + .20 * math.sin(rad)
        box('Rim bolt', (bx, -.184, bz), (.034, .026, .034), boss_mat)

    # Compact hand grip and inset wrist strap that stays neatly inside the buckler outline.
    for height in (-.135, .135):
        box('Grip riser', (0, -.078, height), (.058, .165, .048), rim)
    box('Wrapped hand grip', (0, -.009, 0), (.060, .056, .276), fabric)
    # Compact forearm loop tucked behind the +X half of the buckler.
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
        box('Strap anchor', (.188 + .08 * height, -.120, height), (.085, .038, .048), rim)
