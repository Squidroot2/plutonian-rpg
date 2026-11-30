"""Faceted equipment for the Trader, Soldier, Guard, and Miner."""

import math

from asset_helpers import box, cone, ico, material
from carapace_shield import forearm_strap, mesh_object


HALBERD_HEAD_ROLL = math.pi / 2


def plate(name, outline, center, depth, bevel, materials, *,
          shield=False, double_bevel=False, edge=1):
    """Build a beveled plate from an outline in XY (or XZ for a shield face)."""
    area = sum(x1 * y2 - x2 * y1
               for (x1, y1), (x2, y2) in zip(outline, outline[1:] + outline[:1]))
    if area < 0:
        outline = outline[::-1]
    count = len(outline)
    back, front = depth
    cx, cy = center
    if double_bevel:
        shoulder = (front - back) * .13
        rings = ((bevel, back), (1, back + shoulder), (1, front - shoulder), (bevel, front))
        beveled_rows = (0, 2)
    else:
        rings = ((1, back), (1, back + (front - back) * .30), (bevel, front))
        beveled_rows = (1,)
    points = [(cx + (x - cx) * scale, cy + (y - cy) * scale, z)
              for scale, z in rings for x, y in outline]
    if shield:
        points = [(x, -z, y) for x, y, z in points]
    faces = [tuple(reversed(range(count))), tuple(range(len(points) - count, len(points)))]
    for row in range(len(rings) - 1):
        for i in range(count):
            a = row * count + i
            b = row * count + (i + 1) % count
            faces.append((a, b, b + count, a + count))
    obj = mesh_object(name, points, faces, materials)
    for row in beveled_rows:
        for face in obj.data.polygons[2 + row * count:2 + (row + 1) * count]:
            face.material_index = edge
    return obj


def shaft(name, start, end, radius, mat, *, taper=None, x=0, z=0):
    """An octagonal section along the shared sword/spear forward axis (Blender -Y)."""
    tip = radius if taper is None else taper
    obj = cone(name, (x, -(start + end) / 2, z), radius, end - start, mat, tip)
    obj.rotation_euler.x = math.pi / 2


def dagger():
    alloy = material('Frosted trade steel', (.23, .36, .43), metal=.34)
    edge = material('Honed pale steel', (.45, .57, .61), metal=.40)
    frame = material('Blued tang and fittings', (.092, .153, .188), metal=.35)
    wrap = material('Slate cord grip', (.094, .115, .142))
    # A short, single-edged blade with a clipped tip and a thick spine.
    outline = [(-.055, -.080), (-.062, -.309), (-.021, -.404),
               (.055, -.346), (.070, -.175), (.052, -.086)]
    plate('Clipped blade', outline, (-.023, -.188),
          (-.024, .024), .68, [alloy, edge], double_bevel=True)
    shaft('Cord-wrapped grip', -.109, .073, .045, wrap, taper=.041)
    shaft('Peened butt cap', -.133, -.100, .051, frame)
    box('Thumb stop', (0, -.079, 0), (.150, .058, .073), frame)
    for y in (-.055, -.019, .017, .053):
        shaft('Grip binding', y - .006, y + .006, .046, frame)


def longsword():
    alloy = material('Brushed blue steel', (.28, .40, .47), metal=.36)
    edge = material('Bright edge bevel', (.49, .60, .64), metal=.45)
    fuller = material('Dark blade channel', (.14, .235, .29), metal=.34)
    frame = material('Gunmetal quillons', (.085, .141, .185), metal=.4)
    wrap = material('Dark woven grip', (.055, .072, .095))
    outline = [(-.085, -.113), (-.080, -.605), (-.061, -.830), (0, -.999),
               (.061, -.830), (.080, -.605), (.085, -.113)]
    channel = [(-.017, -.168), (-.017, -.644), (0, -.696),
               (.017, -.644), (.017, -.168)]
    guard = [(-.180, -.164), (-.116, -.115), (.116, -.115), (.180, -.164),
             (.172, -.093), (.121, -.061), (-.121, -.061), (-.172, -.093)]
    # Raise the bevels from both faces so the sword reads from either wrist.
    plate('Tapered sword blade', outline, (0, -.420),
          (-.023, .023), .55, [alloy, edge], double_bevel=True)
    # The middle of this inlay is buried in the blade; only the broad faces show.
    plate('Blued fuller', channel, (0, -.400), (-.024, .024), 1, [fuller], edge=0)
    plate('Swept crossguard', guard, (0, -.104), (-.033, .032), .84, [frame, alloy])
    shaft('Wrapped hand grip', -.102, .080, .043, wrap)
    shaft('Grip ferrule', .059, .080, .049, frame)
    ico('Faceted counterweight', (0, .131, 0), (.064, .049, .041), frame)


def halberd(hand_spacing):
    alloy = material('Guard blue steel', (.23, .36, .43), metal=.36)
    edge = material('Pale blade bevel', (.42, .55, .60), metal=.43)
    frame = material('Octagonal alloy shaft', (.100, .175, .212), metal=.32)
    wrap = material('Basalt insulation', (.051, .072, .086))
    shaft('Pole', -.248, 1.62, .035, frame, taper=.031)
    shaft('Butt shoe', -.283, -.204, .047, alloy, taper=.043)
    for center in (0, hand_spacing):
        shaft('Insulated handhold', center - .086, center + .086, .047, wrap)
    shaft('Head socket', 1.39, 1.73, .054, frame, taper=.041)
    shaft('Thrust spike', 1.69, 1.989, .049, edge, taper=.001)

    # Tall forward-swept bit, with a short hook opposite it.
    bit = [(.023, -1.660), (.239, -1.795), (.288, -1.716), (.298, -1.585),
           (.254, -1.416), (.167, -1.459), (.031, -1.460)]
    hook = [(-.030, -1.650), (-.167, -1.605), (-.197, -1.499),
            (-.133, -1.536), (-.029, -1.528)]
    for name, outline, center, thickness in (
        ('Swept axe bit', bit, (.132, -1.579), .041),
        ('Short return hook', hook, (-.091, -1.574), .026),
    ):
        plate(name, outline, center, (-thickness, thickness), .71, [alloy, edge],
              double_bevel=True)
    for side in (-1, 1):
        for y in (-1.507, -1.615):
            ico('Pinned head fastener', (.043, y, side * .043), (.025, .025, .013), frame)


def pickaxe():
    alloy = material('Weathered ironstone steel', (.160, .235, .277), metal=.28)
    edge = material('Exposed strike facets', (.33, .43, .47), metal=.30)
    frame = material('Hollow mineral-composite haft', (.092, .139, .158))
    wrap = material('Slate grip sleeve', (.082, .096, .123))
    shaft('Composite haft', -.132, .559, .038, frame, taper=.032)
    shaft('Grip sleeve', -.092, .102, .048, wrap, taper=.042)
    shaft('Butt ferrule', -.143, -.103, .049, alloy)
    shaft('Keyed eye', .462, .585, .063, alloy, taper=.054)
    # Alternating broad forge faces give the hooked point a thick, worn section.
    sections = [(-.220, -.455, .036, .033), (-.165, -.489, .047, .038),
                (-.065, -.542, .056, .049), (.068, -.552, .051, .045),
                (.173, -.516, .040, .032), (.237, -.463, .024, .023),
                (.268, -.430, .015, .015)]
    corners = ((-1, -.55), (-.55, -1), (.55, -1), (1, -.55),
               (1, .55), (.55, 1), (-.55, 1), (-1, .55))
    vertices = [(x, y + width * lateral, height * vertical)
                for x, y, width, height in sections for lateral, vertical in corners]
    count = len(corners)
    faces = [tuple(reversed(range(count))), tuple(range(len(vertices) - count, len(vertices)))]
    for start in range(0, len(vertices) - count, count):
        for i in range(count):
            a, b = start + i, start + (i + 1) % count
            faces.append((a, b, b + count, a + count))
    head = mesh_object('Bent pick with short hammer peen', vertices, faces, [alloy, edge])
    for face in head.data.polygons:
        if face.index < 2 or face.index >= len(faces) - count:
            face.material_index = 1
    for side in (-1, 1):
        ico('Haft wedge', (0, -.548, side * .046), (.043, .033, .012), edge)


def shield_fittings(frame, fabric, *, heavy):
    # Same left-hand and forearm layout as the carapace shield.
    for height in (-.129, .129):
        box('Grip riser', (0, -.095, height), (.065, .202, .046), frame)
        x = .216 + .12 * height
        box('Through-bolted strap anchor', (x, -.132, height), (.097, .047, .056), frame)
    box('Insulated hand grip', (0, -.009, 0), (.061, .059, .284), fabric)
    if heavy:
        box('Rear spine stiffener', (.071, -.145, .020), (.061, .043, .540), frame)
    forearm_strap(fabric)


def heavy_shield():
    plate_metal = material('Blue-gray armor panels', (.205, .306, .368), metal=.35)
    frame = material('Deep blue structural frame', (.083, .138, .178), metal=.30)
    bevel = material('Cold rolled rim', (.30, .395, .437), metal=.37)
    fabric = material('Basalt weave straps', (.057, .071, .095))
    center = (.067, .050)
    outline = [(-.285, .298), (-.165, .425), (.302, .425), (.420, .300),
               (.389, -.320), (.252, -.460), (-.119, -.460), (-.253, -.320)]
    plate('Deep rolled perimeter', outline, center, (.145, .195), .91, [frame, bevel],
          shield=True)
    # Split the armor face into three broad replaceable panels.
    panels = (
        [(-.232, .279), (-.132, .367), (.002, .367), (.002, -.387),
         (-.101, -.395), (-.207, -.286)],
        [(.132, .367), (.275, .367), (.367, .278), (.345, -.282),
         (.234, -.395), (.132, -.387)],
        [(.014, .376), (.120, .376), (.120, -.390), (.068, -.416), (.014, -.390)],
    )
    for index, panel in enumerate(panels):
        xs, zs = zip(*panel)
        middle = (sum(xs) / len(xs), sum(zs) / len(zs))
        top = .265 if index == 2 else .222
        plate('Raised center keel' if index == 2 else 'Replaceable side armor',
              panel, middle, (.194, top), .85, [frame if index == 2 else plate_metal, bevel],
              shield=True)
    for x in (-.158, .291):
        for z in (-.286, .279):
            ico('Captive panel bolt', (x, -.224, z), (.026, .015, .026), frame)
    shield_fittings(frame, fabric, heavy=True)


def light_shield():
    face = material('Slate-gray pressed shell', (.23, .32, .37), metal=.21)
    frame = material('Dark metal rim', (.10, .16, .20), metal=.28)
    bevel = material('Pale folded edges', (.36, .445, .478), metal=.28)
    fabric = material('Woven repair straps', (.076, .080, .106))
    center = (.088, .017)
    outline = [(-.166, .146), (-.049, .262), (.207, .247), (.325, .122),
               (.303, -.090), (.151, -.261), (.006, -.268), (-.132, -.105)]
    plate('Folded rim', outline, center, (.146, .183), .89, [frame, bevel], shield=True)
    inner = [(center[0] + (x - center[0]) * .85, center[1] + (z - center[1]) * .85)
             for x, z in outline]
    plate('Single pressed shield shell', inner, center, (.180, .219), .53, [face],
          shield=True, edge=0)
    boss = cone('Octagonal palm boss', (center[0], -.237, center[1]), .096, .068, frame, .058)
    boss.rotation_euler.x = math.pi / 2
    for x, z in ((-.084, .130), (.246, .117), (.076, -.177)):
        ico('Low-profile shell rivet', (x, -.215, z), (.023, .017, .023), bevel)
    shield_fittings(frame, fabric, heavy=False)


HAND_MODELS = {'dagger': dagger, 'longsword': longsword, 'pickaxe': pickaxe}
SHIELD_MODELS = {'heavy_shield': heavy_shield, 'light_shield': light_shield}
HALBERD = 'halberd'
NAMES = (*HAND_MODELS, HALBERD, *SHIELD_MODELS)
