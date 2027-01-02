"""Build placed trap items, their armed floor fixtures, and the sprung jaws."""

import math

import bpy
from asset_helpers import box, center_on_ground, cone, ico, material, save_export
from bombs import cylinder, methane_materials
from frontier_materials import swept_tube
from mathutils import Matrix, Vector

NAMES = (
    'jaw_trap',
    'jaw_trap_armed',
    'jaw_trap_sprung',
    'methane_trip_mine',
    'methane_trip_mine_armed',
)

JAW_RADIUS = 0.37
TEETH_PER_JAW = 7
# Degrees each jaw stands above the floor.
OPEN_ANGLE = 9.0
SPRUNG_ANGLE = 80.0
# Smaller than the set trap, so the packed item fits its pickup bounds.
PACKED_SCALE = 0.58

MINE_PEG_RADIUS = 0.44


def _jaw_materials():
    """Salvaged alloy, pale centiworm chitin, basalt cord, and a cold phosphor plate."""
    return {
        'alloy': material('Trap alloy', (0.15, 0.17, 0.20), metal=0.6, roughness=0.5),
        'edge': material('Trap worn edge', (0.34, 0.37, 0.40), metal=0.75, roughness=0.35),
        'chitin': material('Trap chitin', (0.74, 0.68, 0.55), roughness=0.5),
        'cord': material('Trap basalt cord', (0.20, 0.17, 0.19), roughness=0.9),
        'glow': material('Trap phosphor', (0.30, 0.92, 0.78), emission=3.2, roughness=0.3),
    }


def _jaw(side, angle, mats):
    """Hinge one toothed half ring on the X axis, `angle` degrees above the floor."""
    lift = Matrix.Rotation(side * math.radians(angle), 3, 'X')
    hinge = Vector((0.0, 0.0, 0.055))

    def place(point):
        return hinge + lift @ point

    arc = [
        Vector((math.cos(t) * JAW_RADIUS, side * math.sin(t) * JAW_RADIUS, 0.0))
        for t in (math.pi * i / 12 for i in range(13))
    ]
    swept_tube('Trap jaw', [place(point) for point in arc], 0.026, mats['alloy'], sides=5)
    # Teeth stand off the jaw's plane, so they point up when set and interlock when sprung.
    for index in range(TEETH_PER_JAW):
        stagger = 0.5 if side > 0 else 0.15
        t = math.pi * (index + stagger + 0.18) / TEETH_PER_JAW
        root = Vector((math.cos(t) * JAW_RADIUS, side * math.sin(t) * JAW_RADIUS, 0.0))
        length = 0.15 if index % 2 == 0 else 0.115
        lean = Vector((-math.cos(t) * 0.22, -side * math.sin(t) * 0.22, 1.0)).normalized()
        direction = lift @ lean
        tooth = cone('Trap tooth', place(root) + direction * length * 0.5, 0.034, length, None)
        tooth.data.materials.append(mats['chitin'])
        tooth.rotation_euler = direction.to_track_quat('Z', 'Y').to_euler()


def _jaw_trap(angle, mats, plate_height):
    """Base cross, hinge springs, trigger plate, and both jaws."""
    box('Trap spine', (0.0, 0.0, 0.022), (1.02, 0.10, 0.034), mats['alloy'])
    box('Trap cross brace', (0.0, 0.0, 0.020), (0.10, 0.52, 0.030), mats['alloy'])
    for side in (-1, 1):
        cylinder('Trap hinge', (side * 0.395, 0.0, 0.062), 0.052, 0.075, mats['edge'], vertices=8)
        # A taut cord winding over each spring leaf.
        for turn in range(4):
            coil = box(
                'Trap cord wrap',
                (side * (0.445 + turn * 0.021), 0.0, 0.026),
                (0.016, 0.125, 0.058),
                mats['cord'],
            )
            coil.rotation_euler.z = 0.10 * side
    cylinder('Trap plate rim', (0.0, 0.0, plate_height), 0.150, 0.020, mats['glow'], vertices=12)
    cylinder('Trap plate', (0.0, 0.0, plate_height + 0.008), 0.125, 0.024, mats['edge'], vertices=8)
    for side in (-1, 1):
        _jaw(side, angle, mats)


def build_jaw_trap_armed():
    """Jaws spread flat on the floor with their chitin teeth up."""
    _jaw_trap(OPEN_ANGLE, _jaw_materials(), 0.058)
    center_on_ground()
    save_export('jaw_trap_armed')


def build_jaw_trap_sprung():
    """Jaws clenched upright over a tripped plate."""
    _jaw_trap(SPRUNG_ANGLE, _jaw_materials(), 0.042)
    center_on_ground()
    save_export('jaw_trap_sprung')


def build_jaw_trap():
    """The carried trap: jaws folded shut and lashed with basalt cord."""
    mats = _jaw_materials()
    _jaw_trap(SPRUNG_ANGLE, mats, 0.042)
    for x, height in ((-0.16, 0.38), (0.16, 0.38)):
        loop = [
            Vector(
                (x, math.cos(t) * 0.13, height * 0.5 + 0.03 + math.sin(t) * (height * 0.5 + 0.02))
            )
            for t in (math.tau * i / 14 for i in range(14))
        ]
        swept_tube('Trap lashing', loop, 0.017, mats['cord'], sides=5, closed=True)
    _scale_scene(PACKED_SCALE)
    center_on_ground()
    save_export('jaw_trap')


def _scale_scene(factor):
    for obj in bpy.context.scene.objects:
        if obj.type == 'MESH':
            obj.location *= factor
            obj.scale *= factor


def _mine_body(mats):
    alloy, collar, glow, spark = mats
    cone('Mine skirt', (0.0, 0.0, 0.035), 0.215, 0.07, alloy, top=0.185)
    cylinder('Mine resin band', (0.0, 0.0, 0.088), 0.168, 0.045, glow, vertices=12)
    cone('Mine lid', (0.0, 0.0, 0.130), 0.185, 0.045, alloy, top=0.115)
    for index in range(4):
        angle = index * math.tau / 4 + math.pi / 4
        cylinder(
            'Mine clamp',
            (math.cos(angle) * 0.172, math.sin(angle) * 0.172, 0.085),
            0.020,
            0.115,
            collar,
            vertices=6,
        )
    cylinder('Mine igniter collar', (0.0, 0.0, 0.170), 0.046, 0.045, collar, vertices=8)
    ico('Mine igniter', (0.0, 0.0, 0.212), (0.030, 0.030, 0.036), spark, subdivisions=1)


def build_methane_trip_mine_armed():
    """A squat resin charge with four trip cords strung out to floor pegs."""
    mats = methane_materials()
    cord = material('Mine trip cord', (0.34, 0.25, 0.20), roughness=0.9)
    _mine_body(mats)
    for index in range(4):
        angle = index * math.tau / 4
        out = Vector((math.cos(angle), math.sin(angle), 0.0))
        peg = out * MINE_PEG_RADIUS
        cone('Mine peg', peg + Vector((0.0, 0.0, 0.065)), 0.030, 0.13, mats[1], top=0.018)
        ico('Mine peg ember', peg + Vector((0.0, 0.0, 0.142)), (0.021,) * 3, mats[2])
        start = out * 0.045 + Vector((0.0, 0.0, 0.172))
        end = peg + Vector((0.0, 0.0, 0.112))
        sag = (start + end) * 0.5 - Vector((0.0, 0.0, 0.012))
        swept_tube('Mine trip cord', [start, sag, end], 0.010, cord, sides=5)
    center_on_ground()
    save_export('methane_trip_mine_armed')


def build_methane_trip_mine():
    """The carried charge, its cord coiled around the lid and its pegs strapped on."""
    mats = methane_materials()
    cord = material('Mine trip cord', (0.34, 0.25, 0.20), roughness=0.9)
    _mine_body(mats)
    for turn in range(2):
        ring = [
            Vector((math.cos(t) * 0.105, math.sin(t) * 0.105, 0.162 + turn * 0.022))
            for t in (math.tau * i / 14 for i in range(14))
        ]
        swept_tube('Mine coiled cord', ring, 0.013, cord, sides=5, closed=True)
    for side in (-1, 1):
        peg = cone('Mine stowed peg', (side * 0.212, 0.0, 0.085), 0.024, 0.15, mats[1], top=0.014)
        peg.rotation_euler.x = math.pi / 2
    center_on_ground()
    save_export('methane_trip_mine')


def build_all(reset_fn):
    for builder in (
        build_jaw_trap,
        build_jaw_trap_armed,
        build_jaw_trap_sprung,
        build_methane_trip_mine,
        build_methane_trip_mine_armed,
    ):
        reset_fn()
        builder()
