"""Procedural Blender art for the backgrounds roster armor and headgear.

Ten pieces across four weight classes, authored in Pluto's constructed-gear
vocabulary (glacier ceramic slabs, salvaged Relay alloy, woven basalt fibre,
fired stone, and restrained amber/cyan accents) rather than medieval Earth forms.
"""

import math

import bmesh
import bpy

from asset_helpers import box, cone, ico, material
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

BONES = {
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


def frustum_shell(name, z_bottom, z_top, rx_bottom, ry_bottom, rx_top, ry_top,
                  mat, segments=12, offset_y=0.0):
    """Build a closed faceted elliptical frustum shell wrapping the Plutonian mantle."""
    vertices = []
    for z, rx, ry in [(z_bottom, rx_bottom, ry_bottom), (z_top, rx_top, ry_top)]:
        for idx in range(segments):
            angle = 2 * math.pi * idx / segments + math.pi / segments
            vertices.append((rx * math.cos(angle), offset_y + ry * math.sin(angle), z))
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


def curved_arc_plate(name, z_bottom, z_top, r_inner, r_outer, start_deg, end_deg,
                     mat, steps=6, rx_scale=1.0, ry_scale=1.0, offset_y=0.0):
    """Build a thick faceted arc segment around Z (0 deg = +X, -90 deg = -Y front)."""
    vertices = []
    for z in (z_bottom, z_top):
        for r in (r_inner, r_outer):
            for step in range(steps + 1):
                deg = start_deg + (end_deg - start_deg) * step / steps
                rad = math.radians(deg)
                vertices.append((
                    r * rx_scale * math.cos(rad),
                    offset_y + r * ry_scale * math.sin(rad),
                    z,
                ))
    n = steps + 1
    # Ring offsets: 0=bot_in, n=bot_out, 2n=top_in, 3n=top_out.
    faces = []
    for i in range(steps):
        # Outer wall, inner wall, top rim, bottom rim.
        faces.extend([
            (n + i, n + i + 1, 3 * n + i + 1, 3 * n + i),
            (i, 2 * n + i, 2 * n + i + 1, i + 1),
            (2 * n + i, 3 * n + i, 3 * n + i + 1, 2 * n + i + 1),
            (i, i + 1, n + i + 1, n + i),
        ])
    # End caps at start and end angles.
    faces.extend([
        (0, n, 3 * n, 2 * n),
        (steps, 2 * n + steps, 3 * n + steps, n + steps),
    ])
    return solid_mesh(name, vertices, faces, [mat])


def heavy_armor():
    """Soldier's frontline layered ceramic cuirass: overlapping slabs, armored gorget, angular cowls."""
    ceramic = material('Frontline glacier ceramic', (.22, .34, .41), metal=.28)
    upper = material('Upper brow ceramic', (.28, .41, .48), metal=.32)
    chassis = material('Basalt alloy sub-frame', (.062, .095, .128), metal=.46)
    edge = material('Frosted clamp alloy', (.40, .53, .60), metal=.62)
    ochre = material('Frontline unit ochre', (.54, .25, .058))
    amber = material('Frontline amber tally', (.85, .36, .06), emission=1.1)

    # Dark alloy torso harness wrapping the mantle, clear of arm swings (|x| <= 0.34).
    chamfered_plate('Armor core torso', (0, -.015, .98), (.56, .52, .50), chassis, .028)

    # Stepped two-tier overlapping glacier-blue ceramic chest slabs.
    upper_chest = chamfered_plate('Upper chest slab', (0, -.335, 1.10), (.50, .11, .22), upper, .022)
    upper_chest.rotation_euler.x = .12
    lower_chest = chamfered_plate('Lower chest slab', (0, -.355, .86), (.48, .10, .24), ceramic, .020)
    lower_chest.rotation_euler.x = -.10

    # Twin horizontal frontline unit slits on upper chest brow (matching heavy shield).
    chamfered_plate('Chest ochre plate', (0, -.395, 1.11), (.20, .022, .062), ochre, .006)
    for z in (1.08, 1.14):
        box('Chest amber slit', (0, -.407, z), (.13, .012, .015), amber)

    # Armored hexagonal throat gorget framing the collar without obstructing head rotation.
    chamfered_plate('Armored gorget', (0, -.18, 1.26), (.40, .24, .11), chassis, .022)
    chamfered_plate('Gorget front lip', (0, -.295, 1.265), (.28, .055, .085), edge, .012)

    # Layered dorsal ceramic back plates (staying within y <= 0.34 for holstered shields/muskets).
    chamfered_plate('Upper back slab', (0, .275, 1.09), (.50, .10, .24), upper, .020)
    chamfered_plate('Lower back slab', (0, .290, .85), (.48, .095, .24), ceramic, .018)
    box('Rear unit amber slit', (0, .332, 1.11), (.16, .014, .024), amber)

    # Broad angular shoulder cowls & segmented hip tasset plates.
    for side in (-1, 1):
        cowl = chamfered_plate('Shoulder cowl', (side * .335, -.01, 1.27),
                               (.24, .36, .115), upper, .022)
        cowl.rotation_euler.y = side * -.20
        chamfered_plate('Shoulder clamp bolt', (side * .345, -.01, 1.335),
                        (.078, .15, .036), edge, .008)
        chamfered_plate('Side armor clamp', (side * .305, -.01, .97),
                        (.10, .46, .44), chassis, .018)
        tasset = chamfered_plate('Hip tasset plate', (side * .285, -.10, .71),
                                 (.25, .35, .135), ceramic, .016)
        tasset.rotation_euler.y = side * -.18
    chamfered_plate('Front hip skirt', (0, -.365, .70), (.34, .078, .135), chassis, .014)


def heavy_helmet():
    """Soldier's frontline ceramic cowl: stepped brow visor, armored cheeks, crown ridge between horns."""
    ceramic = material('Frontline glacier ceramic', (.22, .34, .41), metal=.28)
    upper = material('Upper brow ceramic', (.28, .41, .48), metal=.32)
    chassis = material('Basalt alloy sub-frame', (.062, .095, .128), metal=.46)
    edge = material('Frosted clamp alloy', (.40, .53, .60), metal=.62)
    amber = material('Frontline amber tally', (.85, .36, .06), emission=1.1)

    # Heavy forward-projecting angular brow visor above the large glowing eyes.
    brow = chamfered_plate('Armored brow visor', (0, -.255, 1.815), (.68, .17, .125), upper, .022)
    brow.rotation_euler.x = -.14
    chamfered_plate('Brow under-bezel', (0, -.295, 1.765), (.62, .085, .048), chassis, .010)
    for z in (1.805, 1.840):
        box('Brow amber slit', (0, -.345, z), (.16, .014, .015), amber)

    # Armored temple & cheek plates framing the face while leaving the eyes fully open.
    for side in (-1, 1):
        chamfered_plate('Cheek armor plate', (side * .405, -.02, 1.61),
                        (.105, .48, .38), ceramic, .020)
        chamfered_plate('Cheek clamp lug', (side * .460, -.04, 1.64),
                        (.036, .18, .085), edge, .009)
        # Horn-base collar ring cleanly framing each sensory horn at x = +-0.28, y = 0.015.
        ring = cone('Horn base collar', (side * .28, .015, 1.82), .105, .060, chassis, top=.092)
        ring.rotation_euler.x = 0

    # Stepped central crown spine strictly between the sensory horns (|x| <= 0.18).
    chamfered_plate('Crown spine base', (0, .01, 1.915), (.34, .56, .095), chassis, .018)
    chamfered_plate('Crown spine plate', (0, -.01, 1.970), (.24, .50, .065), upper, .014)

    # Layered rear cranial armor shell with subtle rear unit beacon bar.
    chamfered_plate('Occipital armor plate', (0, .285, 1.66), (.64, .125, .42), ceramic, .022)
    chamfered_plate('Rear ridge cap', (0, .335, 1.74), (.46, .065, .24), chassis, .014)
    box('Rear helmet amber bar', (0, .372, 1.76), (.18, .012, .024), amber)


def mining_gear():
    """Miner's deep-seam harness: insulated basalt vest, ceramic blast baffle, dorsal filter pack."""
    vest = material('Insulated basalt weave', (.062, .076, .092))
    ceramic = material('Miner slate ceramic', (.22, .32, .38), metal=.26)
    frame = material('Salvaged alloy frame', (.14, .20, .24), metal=.52)
    ochre = material('Miner hazard ochre', (.58, .31, .068))
    gauge = material('Seam frost marker', (.14, .68, .72), emission=.85)

    # Insulated heavy basalt work bib wrapping the mantle cleanly (inradius clears mantle at all z).
    frustum_shell('Insulated miner vest', .66, 1.23, .420, .395, .285, .270, vest)

    # Asymmetric bolted ceramic blast baffle across the chest and shoulders.
    baffle = chamfered_plate('Chest blast baffle', (0, -.345, 1.01), (.44, .095, .32), ceramic, .020)
    baffle.rotation_euler.x = .06
    chamfered_plate('Chest clamp frame', (0, -.385, 1.07), (.46, .035, .072), frame, .009)
    box('Miner hazard chest band', (0, -.400, .93), (.34, .018, .052), ochre)
    box('Frost seam gauge', (-.13, -.405, 1.07), (.065, .014, .026), gauge)

    # Reinforced shoulder straps and protective shoulder yoke pads.
    for side in (-1, 1):
        pad = chamfered_plate('Shoulder yoke pad', (side * .275, -.01, 1.235),
                              (.16, .30, .075), frame, .016)
        pad.rotation_euler.y = side * -.18
        box('Shoulder hazard stripe', (side * .28, -.08, 1.275), (.085, .10, .016), ochre)
        # Compact hip methane-sample canister clipped to the work belt.
        pod = cone('Hip filter canister', (side * .365, -.06, .75), .058, .17, frame, top=.054)
        pod.rotation_euler.x = 0

    # Utility belt and dorsal twin-canister methane filter pack on the upper back.
    frustum_shell('Utility work belt', .72, .81, .418, .398, .398, .378, frame)
    chamfered_plate('Dorsal pack chassis', (0, .285, 1.01), (.40, .11, .34), ceramic, .020)
    for side in (-1, 1):
        tank = cone('Dorsal filter tank', (side * .12, .335, 1.00), .068, .28, frame, top=.062)
        tank.rotation_euler.x = 0
        box('Tank hazard collar', (side * .12, .340, 1.08), (.142, .085, .032), ochre)


def miner_helmet():
    """Miner's hard-cap with twin horn clearance and a bright forward brow work-lamp."""
    shell = material('Miner slate ceramic', (.24, .34, .40), metal=.28)
    rim = material('Gunmetal hard-cap rim', (.078, .112, .142), metal=.48)
    ochre = material('Miner hazard ochre', (.58, .31, .068))
    lamp = material('Mining work lamp', (1.0, .82, .46), emission=3.0)

    # Narrow central hard-cap dome seated cleanly between the sensory horns (|x| <= 0.19).
    chamfered_plate('Hard-cap crown', (0, .01, 1.915), (.36, .58, .12), shell, .026)
    chamfered_plate('Crown ridge rib', (0, .01, 1.985), (.12, .52, .042), ochre, .010)

    # Sturdy faceted brow rim and rear hard-hat skirt with open horn clearance.
    brow = chamfered_plate('Hard-cap brow rim', (0, -.26, 1.795), (.62, .14, .085), rim, .016)
    brow.rotation_euler.x = -.10
    chamfered_plate('Rear hard-cap shell', (0, .27, 1.69), (.60, .12, .32), shell, .022)
    chamfered_plate('Rear battery housing', (0, .335, 1.66), (.26, .075, .15), rim, .014)

    for side in (-1, 1):
        chamfered_plate('Temple dust guard', (side * .385, .04, 1.66),
                        (.075, .40, .26), shell, .016)
        box('Temple hazard strip', (side * .426, .04, 1.72), (.014, .22, .042), ochre)

    # Prominent central mining headlamp mounted above the eyes.
    chamfered_plate('Headlamp housing', (0, -.325, 1.835), (.20, .11, .125), rim, .016)
    chamfered_plate('Headlamp ochre collar', (0, -.365, 1.835), (.215, .035, .135), ochre, .008)
    chamfered_plate('Headlamp lens', (0, -.386, 1.835), (.145, .022, .078), lamp, .006)


def guard_armor():
    """Gelida Guard patrol cuirass: structured indigo coat, trapezoidal ceramic plates, watch bars."""
    coat = material('Gelida patrol weave', (.065, .092, .148))
    ceramic = material('Gelida ceramic plate', (.23, .35, .42), metal=.26)
    frame = material('Guard graphite trim', (.068, .105, .140), metal=.46)
    ochre = material('Guard ochre enamel', (.54, .25, .056))
    amber = material('Guard amber bar', (.85, .36, .06), emission=1.2)

    # Structured formal Gelida patrol mantle coat wrapping the torso cleanly.
    frustum_shell('Gelida patrol coat', .64, 1.24, .422, .398, .282, .268, coat)
    # High structured standing collar.
    curved_arc_plate('Standing guard collar', 1.20, 1.31, .21, .275, -45, 225, frame,
                     steps=8, rx_scale=1.08, ry_scale=1.0)

    # Clean trapezoidal ceramic chest & back plates framed by vertical architectural ribs (no cross).
    chamfered_plate('Guard chest plate', (0, -.345, 1.02), (.44, .095, .38), ceramic, .020)
    chamfered_plate('Guard back plate', (0, .295, 1.02), (.44, .095, .38), ceramic, .020)
    for side in (-1, 1):
        box('Chest framing rib', (side * .165, -.392, 1.02), (.042, .026, .34), frame)
        box('Back framing rib', (side * .165, .342, 1.02), (.042, .026, .34), frame)
        # Structured angular epaulet plates.
        epaulet = chamfered_plate('Guard epaulet', (side * .295, -.01, 1.245),
                                  (.175, .28, .072), ceramic, .016)
        epaulet.rotation_euler.y = side * -.18
        box('Epaulet watch trim', (side * .305, -.01, 1.285), (.12, .18, .016), ochre)

    # Horizontal Gelida watch badge bar on upper chest & back.
    chamfered_plate('Guard chest badge', (0, -.396, 1.12), (.22, .022, .048), ochre, .006)
    box('Guard chest amber slit', (0, -.408, 1.12), (.14, .012, .018), amber)
    box('Guard back amber slit', (0, .348, 1.12), (.16, .012, .020), amber)

    # Segmented patrol belt with trapezoidal clasp.
    frustum_shell('Guard patrol belt', .73, .81, .418, .396, .400, .378, frame)
    chamfered_plate('Guard belt clasp', (0, -.398, .77), (.15, .045, .095), ceramic, .010)


def guard_helmet():
    """Gelida Guard watch helm: sleek ceramic brow band and tall geometric fin crest between horns."""
    ceramic = material('Gelida ceramic plate', (.23, .35, .42), metal=.26)
    frame = material('Guard graphite trim', (.068, .105, .140), metal=.46)
    ochre = material('Guard ochre enamel', (.54, .25, .056))
    amber = material('Guard amber bar', (.85, .36, .06), emission=1.2)

    # Sleek chamfered ceramic brow band hugging above the glowing eyes.
    brow = chamfered_plate('Guard brow band', (0, -.25, 1.805), (.58, .12, .088), ceramic, .018)
    brow.rotation_euler.x = -.12
    box('Guard brow ochre stripe', (0, -.310, 1.805), (.34, .016, .030), ochre)

    # Streamlined temple plates & authoritative rear cranial neck-guard.
    for side in (-1, 1):
        chamfered_plate('Guard temple plate', (side * .380, .03, 1.65),
                        (.068, .38, .30), ceramic, .016)
        box('Temple trim rail', (side * .418, .03, 1.66), (.014, .28, .044), frame)
    chamfered_plate('Guard rear shell', (0, .275, 1.64), (.58, .115, .38), ceramic, .020)
    chamfered_plate('Guard neck flange', (0, .295, 1.44), (.52, .10, .11), frame, .016)

    # Tall architectural Gelida dorsal fin crest cleanly between the sensory horns (|x| <= 0.16).
    chamfered_plate('Crown saddle', (0, .01, 1.91), (.32, .56, .085), frame, .016)
    # Tapered angular trapezoidal crest fin (Old Relay monolith geometry).
    crest_verts = [
        (-.048, -.24, 1.94), (.048, -.24, 1.94),
        (.048, .26, 1.94), (-.048, .26, 1.94),
        (-.024, -.17, 2.18), (.024, -.17, 2.18),
        (.024, .22, 2.14), (-.024, .22, 2.14),
    ]
    crest_faces = [
        (3, 2, 1, 0), (4, 5, 6, 7),
        (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7),
    ]
    solid_mesh('Gelida watch crest', crest_verts, crest_faces, [ceramic])
    box('Crest amber edge', (0, -.212, 2.055), (.030, .026, .165), amber)


def common_clothes():
    """Everyday insulated Plutonian travel tunic: layered slate weave, folded cowl, diagonal utility sash."""
    tunic = material('Insulated travel weave', (.16, .23, .28))
    cowl = material('Charcoal basalt cowl', (.068, .090, .114))
    strap = material('Woven utility strap', (.048, .056, .068))
    trim = material('Weathered travel ochre', (.42, .26, .12))
    clasp = material('Dull alloy clasp', (.32, .40, .45), metal=.46)

    # Layered matte insulated blue-gray travel tunic over the mantle.
    frustum_shell('Travel tunic body', .64, 1.23, .422, .398, .282, .268, tunic)
    # Thick folded weatherproof neck cowl.
    frustum_shell('Insulated neck cowl', 1.15, 1.27, .335, .300, .272, .250, cowl)
    # Subtle hem trim band at bottom of tunic.
    frustum_shell('Tunic hem trim', .63, .69, .432, .408, .418, .394, trim)

    # Wide woven utility belt + compact hip travel pouch.
    frustum_shell('Travel waist belt', .73, .81, .418, .396, .400, .378, strap)
    chamfered_plate('Belt utility clasp', (0, -.398, .77), (.11, .036, .072), clasp, .009)
    chamfered_plate('Hip travel pouch', (.36, -.09, .75), (.095, .14, .13), trim, .014)

    # Asymmetric diagonal cross-body utility sash (single diagonal strap — zero cross).
    sash_front = chamfered_plate('Front utility sash', (0, -.340, 1.00), (.085, .040, .54), strap, .009)
    sash_front.rotation_euler.y = .48
    sash_front.rotation_euler.x = .14
    sash_back = chamfered_plate('Back utility sash', (0, .318, 1.00), (.085, .040, .54), strap, .009)
    sash_back.rotation_euler.y = -.48
    sash_back.rotation_euler.x = -.14
    chamfered_plate('Sash chest toggle', (-.06, -.360, 1.08), (.072, .032, .056), clasp, .008)


def explorer_hat():
    """Explorer's horned cold-shelf hat: wide hexagonal glare-brim with open horn ports & low faceted crown."""
    fabric = material('Weathered shelf weave', (.18, .25, .30))
    underbrim = material('Dark glare-cut lining', (.058, .076, .095))
    band = material('Explorer ochre band', (.48, .28, .10))
    clasp = material('Survey brass-alloy tab', (.36, .46, .51), metal=.52)

    # Low faceted hexagonal crown seated cleanly between the sensory horns (|x| <= 0.19).
    frustum_shell('Explorer hat crown', 1.80, 1.99, .205, .265, .145, .195, fabric, segments=8)
    frustum_shell('Explorer hatband', 1.81, 1.865, .212, .272, .204, .264, band, segments=8)

    # Wide cold-shelf glare-brim built as four joined angular panels leaving clean open notches
    # around both sensory horns at (+-0.28, +0.015).
    front_brim = chamfered_plate('Front glare brim', (0, -.295, 1.800), (.78, .28, .048), fabric, .012)
    front_brim.rotation_euler.x = -.14
    rear_brim = chamfered_plate('Rear weather brim', (0, .275, 1.795), (.74, .26, .046), fabric, .012)
    rear_brim.rotation_euler.x = .16
    for side in (-1, 1):
        # Outer side wing flanking outside each horn (x = +-0.43), leaving the horn port open!
        wing = chamfered_plate('Side brim wing', (side * .435, .015, 1.798),
                               (.14, .42, .044), fabric, .011)
        wing.rotation_euler.y = side * -.16
        box('Horn port collar trim', (side * .28, -.135, 1.818), (.13, .032, .028), underbrim)

    # Compact survey glare-tab fastener on the front hatband.
    chamfered_plate('Survey brim clasp', (0, -.285, 1.845), (.11, .036, .052), clasp, .008)


def robes():
    """Mystic's contemplative vestments: long midnight-indigo drape, sculpted frost cowl, subtle cyan trim."""
    robe = material('Nocturnal indigo weave', (.10, .115, .225))
    cowl = material('Frost-slate cowl weave', (.24, .34, .42))
    sash = material('Deep astral stole', (.055, .065, .135))
    thread = material('Subtle phosphor trim', (.16, .68, .64), emission=.65)

    # Flowing full-length faceted robe draping cleanly over the mantle (inradius clears mantle everywhere).
    frustum_shell('Mystic robe body', .50, 1.23, .450, .425, .285, .270, robe)
    frustum_shell('Robe hem band', .49, .55, .458, .434, .444, .420, cowl)

    # Sculpted geometric shoulder cowl framing the neck and upper chest.
    frustum_shell('Mystic shoulder cowl', 1.10, 1.28, .385, .345, .280, .258, cowl)
    # Raised rear contemplation hood-fold resting behind the neck (clear of head/horns).
    hood = chamfered_plate('Folded cowl hood', (0, .275, 1.24), (.36, .14, .13), cowl, .022)
    hood.rotation_euler.x = .24

    # Twin parallel vertical contemplation ribbons (parallel pair — zero cross!).
    for side in (-1, 1):
        front_ribbon = chamfered_plate('Front stole ribbon', (side * .125, -.372, .86),
                                       (.075, .038, .62), sash, .008)
        front_ribbon.rotation_euler.x = .19
        box('Front phosphor thread', (side * .125, -.392, .86), (.018, .012, .56), thread)
        back_ribbon = chamfered_plate('Back stole ribbon', (side * .125, .348, .86),
                                      (.075, .038, .62), sash, .008)
        back_ribbon.rotation_euler.x = -.19
        box('Back phosphor thread', (side * .125, .368, .86), (.018, .012, .56), thread)

    # Subtle woven waist cord binding the robe.
    frustum_shell('Mystic waist cord', .78, .83, .408, .384, .398, .374, sash)


def fine_clothes():
    """Trader's tailored Gelida merchant coat: slate-teal asymmetric lapel, silver collar, crystal pin."""
    coat = material('Tailored teal-slate weave', (.16, .28, .35))
    lining = material('Deep midnight under-tunic', (.060, .088, .122))
    collar_mat = material('Silver-frost weave', (.40, .52, .58))
    trim = material('Burnished ochre trim', (.64, .36, .10), metal=.44)
    crystals = crystal_materials()

    # Tailored double-layered merchant coat wrapping cleanly over the mantle.
    frustum_shell('Tailored merchant coat', .62, 1.23, .426, .402, .284, .270, coat)
    frustum_shell('Merchant coat hem trim', .61, .67, .436, .412, .422, .398, trim)

    # Asymmetric folded diagonal lapel across the front chest (distinctive civic tailoring).
    lapel = chamfered_plate('Asymmetric front lapel', (.045, -.340, 1.03),
                            (.32, .065, .34), lining, .014)
    lapel.rotation_euler.y = -.24
    lapel.rotation_euler.x = .14
    lapel_edge = chamfered_plate('Lapel ochre piping', (-.095, -.365, 1.04),
                                 (.032, .034, .36), trim, .006)
    lapel_edge.rotation_euler.y = -.24
    lapel_edge.rotation_euler.x = .14

    # High crisp standing silver-frost collar with warm burnished rim.
    curved_arc_plate('Tailored standing collar', 1.20, 1.32, .215, .278, -35, 215, collar_mat,
                     steps=8, rx_scale=1.08, ry_scale=1.0)
    curved_arc_plate('Collar ochre rim', 1.305, 1.335, .218, .282, -35, 215, trim,
                     steps=8, rx_scale=1.08, ry_scale=1.0)

    # Structured tailored shoulder accents (sleek civic silhouette, not heavy armor).
    for side in (-1, 1):
        sh = chamfered_plate('Tailored shoulder cap', (side * .295, -.01, 1.235),
                             (.145, .26, .055), collar_mat, .012)
        sh.rotation_euler.y = side * -.18
        box('Shoulder piping', (side * .305, -.01, 1.268), (.035, .22, .014), trim)

    # Layered merchant sash-belt with burnished front & rear clasps + crystal lapel pin.
    frustum_shell('Merchant waist sash', .74, .82, .416, .394, .398, .376, lining)
    chamfered_plate('Merchant belt clasp', (0, -.402, .78), (.15, .038, .085), trim, .010)
    chamfered_plate('Merchant rear belt plate', (0, .388, .78), (.20, .030, .068), trim, .008)
    sliver('Crystal lapel pin', (.11, -.386, 1.12), (.045, .042, .058), crystals)


BUILDERS = {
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
