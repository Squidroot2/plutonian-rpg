"""Build Nivalis's inhabited ceramic shelters in the outpost scene."""

import math
from dataclasses import dataclass
from itertools import pairwise

import bpy
import facets
from asset_helpers import box, cone, ico, material
from mathutils import Vector

SOLID = 'Village solid '
TRIM = 'Village trim '


@dataclass(frozen=True)
class Home:
    name: str
    center: tuple
    inward: tuple
    width: float
    depth: float
    shoulder: float
    crown: float
    bevel: float
    cots: tuple


# Positions and orientation use the same X/Z coordinates as the game.
HOMES = (
    Home('Family', (-10, -1), (-1, 0), 7.2, 7.2, 2.9, 4.2, 0.9, ((-2.30, -0.25), (2.30, -0.25))),
    Home('Workshop', (-13, 8), (-1, 0), 6.6, 7.2, 3.2, 5.05, 0.61, ((-2.08, 0.32),)),
    Home('Orla', (12, 10), (1, 0), 5.7, 5.6, 2.72, 3.37, 0.72, ((-1.69, 0.24),)),
    Home('Keeper', (5.5, 17), (0, 1), 4.6, 4.4, 2.72, 4.25, 0.48, ((-1.27, 0.22),)),
    Home(
        'Barracks', (-9, -10.15), (-1, 0), 6.8, 7.0, 3.04, 3.79, 0.46, ((-2.22, 1.62), (2.22, 1.62))
    ),
)


def remove_homes():
    prefixes = ('Habitat ', 'Lit doorway', 'Window', SOLID, TRIM)
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(prefixes):
            bpy.data.objects.remove(obj, do_unlink=True)


class Shelter:
    def __init__(self, home, palette):
        self.home = home
        self.mat = palette
        self.box, self.ico, self.cone = box, ico, cone
        self.x, self.z = home.center
        self.inward = Vector((home.inward[0], -home.inward[1], 0))
        self.side = Vector((self.inward.y, -self.inward.x, 0))
        self.angle = math.atan2(self.side.y, self.side.x)
        shelf = bpy.data.objects['Ice shelf']
        bpy.context.view_layer.update()
        heights = []
        for u in (-home.width / 2, home.width / 2):
            for v in (-home.depth / 2, home.depth / 2):
                edge = self.point((u, v, 0), floor=0)
                probe = shelf.matrix_world.inverted() @ (edge + Vector((0, 0, 10)))
                direction = shelf.matrix_world.inverted().to_3x3() @ Vector((0, 0, -1))
                hit, point, _, _ = shelf.ray_cast(probe, direction)
                if not hit:
                    raise RuntimeError(f'{home.name} extends past the ice shelf')
                heights.append((shelf.matrix_world @ point).z)
        self.floor = max(heights) + 0.035

    def point(self, local, floor=None):
        u, v, h = local
        height = self.floor if floor is None else floor
        return Vector((self.x, -self.z, height + h)) + u * self.side + v * self.inward

    def name(self, part, solid=False):
        return f'{SOLID if solid else TRIM}{self.home.name} {part}'

    def block(self, part, pos, size, mat, solid=False, angle=0):
        obj = self.box(self.name(part, solid), self.point(pos), size, self.mat[mat])
        obj.rotation_euler.z = self.angle + angle
        return obj

    def crystal(self, part, pos, size, mat):
        return self.ico(self.name(part), self.point(pos), size, self.mat[mat], 1)

    def cup(self, part, pos, radius, height, mat, top=None):
        return self.cone(
            self.name(part),
            self.point(pos),
            radius,
            height,
            self.mat[mat],
            radius if top is None else top,
        )

    def beam(self, part, a, b, width, mat):
        start, end = self.point(a), self.point(b)
        direction = end - start
        beam = self.box(
            self.name(part),
            (start + end) / 2,
            (width, width, direction.length + 0.015),
            self.mat[mat],
        )
        beam.rotation_mode = 'QUATERNION'
        beam.rotation_quaternion = direction.to_track_quat('Z', 'Y')

    def panel(self, part, face, back, surface, lining):
        count = len(face)
        faces = [tuple(range(count)), tuple(reversed(range(count, 2 * count)))]
        for i in range(count):
            j = (i + 1) % count
            faces.append((i, i + count, j + count, j))
        name = self.name(part, solid=True)
        data = bpy.data.meshes.new(name)
        data.from_pydata([self.point(p) for p in (*face, *back)], [], faces)
        data.update()
        obj = bpy.data.objects.new(name, data)
        bpy.context.collection.objects.link(obj)
        data.materials.append(self.mat[surface])
        data.materials.append(self.mat[lining])
        data.polygons[1].material_index = 1

    def ring(self, h, inset=0, ratio=1, shift=0):
        w = self.home.width * ratio / 2 - inset
        d = self.home.depth * ratio / 2 - inset
        c = self.home.bevel * ratio
        return [
            (x + shift, v, h)
            for x, v in (
                (-w + c, -d),
                (w - c, -d),
                (w, -d + c),
                (w, d - c),
                (w - c, d),
                (-w + c, d),
                (-w, d - c),
                (-w, -d + c),
            )
        ]

    def shell(self):
        h = self.home
        bottom = self.ring(0)
        self.panel('deck', bottom, self.ring(-0.27), 'deck', 'frame')
        upper = self.ring(h.shoulder)
        inner = self.ring(0, 0.15)
        inner_upper = self.ring(h.shoulder, 0.15)
        for i in range(1, len(bottom)):
            j = (i + 1) % len(bottom)
            self.panel(
                f'wall {i}',
                [bottom[i], bottom[j], upper[j], upper[i]],
                [inner[i], inner[j], inner_upper[j], inner_upper[i]],
                'shell',
                'lining',
            )
            self.beam('inner rib', inner[i], inner_upper[i], 0.10, 'frame')
        self.hatch()
        ratio, shift = {
            'Family': (0.50, 0),
            'Workshop': (0.40, 0.25),
            'Orla': (0.53, -0.56),
            'Keeper': (0.38, 0.20),
            'Barracks': (0.78, 0),
        }[h.name]
        eave = self.ring(h.shoulder, -0.09)
        crest = self.ring(h.crown, ratio=ratio, shift=shift)
        inside_crest = self.ring(h.crown - 0.12, 0.11, ratio, shift)
        for i in range(len(eave)):
            j = (i + 1) % len(eave)
            self.panel(
                f'vault facet {i}',
                [eave[i], eave[j], crest[j], crest[i]],
                [inner_upper[i], inner_upper[j], inside_crest[j], inside_crest[i]],
                'basalt',
                'lining',
            )
            self.beam('eave band', eave[i], eave[j], 0.12, 'frame')
        self.panel('crown', crest, inside_crest, 'basalt', 'lining')

    def siding(self):
        for u in (-self.home.width / 2, self.home.width / 2):
            for v in (-1.22, 1.22):
                self.block(
                    'Alloy seam',
                    (u, v, self.home.shoulder / 2),
                    (0.075, 0.17, self.home.shoulder - 0.08),
                    'frame',
                )
            sign = math.copysign(1, u)
            self.viewport(u, sign)
            if self.home.name == 'Barracks':
                self.viewport(u - sign * 0.15, -sign)

    def viewport(self, surface, normal):
        self.block(
            'Viewport frame', (surface + normal * 0.025, 0, 1.92), (0.12, 1.48, 0.56), 'frame'
        )
        self.block(
            'Recessed viewport',
            (surface + normal * 0.094, 0, 1.94),
            (0.045, 1.21, 0.28),
            'blue' if self.home.name == 'Keeper' else 'amber',
        )
        for v in (-0.41, 0, 0.41):
            self.block(
                'Viewport grille',
                (surface + normal * 0.124, v, 1.94),
                (0.079, 0.075, 0.32),
                'lining',
            )

    def hatch(self):
        h = self.home
        front = -h.depth / 2
        extent = h.width / 2 - h.bevel
        door = [(-0.96, 0), (-0.96, 1.96), (-0.68, 2.47), (0.68, 2.47), (0.96, 1.96), (0.96, 0)]

        def wall(part, profile):
            self.panel(
                part,
                [(u, front, y) for u, y in profile],
                [(u, front + 0.15, y) for u, y in profile],
                'shell',
                'lining',
            )

        wall('left jamb', [(-extent, 0), *door[:3], (-0.68, h.shoulder), (-extent, h.shoulder)])
        wall(
            'right jamb',
            [door[-1], (extent, 0), (extent, h.shoulder), (0.68, h.shoulder), *door[3:5]],
        )
        wall('lintel', [door[2], door[3], (0.68, h.shoulder), (-0.68, h.shoulder)])
        for (a, y), (b, z) in pairwise(door):
            self.beam('hatch collar', (a, front - 0.02, y), (b, front - 0.02, z), 0.13, 'frame')
        self.beam(
            'hatch tracer', (-0.46, front - 0.1, 2.49), (0.46, front - 0.1, 2.49), 0.047, 'amber'
        )
        ramp = [
            (-0.87, front - 0.92, -0.20),
            (0.87, front - 0.92, -0.20),
            (0.87, front + 0.04, 0),
            (-0.87, front + 0.04, 0),
        ]
        self.panel('threshold ramp', ramp, [(u, v, y - 0.09) for u, v, y in ramp], 'deck', 'frame')

    def cot(self, number, u, v):
        label = f'bed {number}'
        self.block(f'{label} frame', (u, v, 0.17), (0.88, 2.27, 0.34), 'frame', solid=True)
        self.block(f'{label} mattress', (u, v, 0.41), (0.86, 2.19, 0.15), 'mattress', solid=True)
        fabric = {
            'Family': 'rust',
            'Workshop': 'ochre',
            'Orla': 'violet',
            'Keeper': 'teal',
            'Barracks': 'mattress',
        }[self.home.name]
        self.block(f'{label} blanket', (u, v - 0.21, 0.505), (0.89, 1.55, 0.04), fabric)
        self.block(f'{label} folded seam', (u, v + 0.47, 0.532), (0.90, 0.12, 0.04), fabric)
        self.crystal(f'{label} headrest', (u, v + 0.81, 0.54), (0.34, 0.24, 0.08), 'linen')

    def furnish(self):
        for index, (u, v) in enumerate(self.home.cots, 1):
            self.cot(index, u, v)
        self.block(
            'rear cabinet',
            (0, self.home.depth / 2 - 0.49, 0.34),
            (1.66, 0.57, 0.68),
            'frame',
            solid=True,
        )
        self.crystal(
            'caged hearth glass',
            (0.60, self.home.depth / 2 - 0.51, 0.92),
            (0.12, 0.12, 0.26),
            'blue' if self.home.name == 'Keeper' else 'amber',
        )
        self.belongings()
        getattr(self, self.home.name.lower())()

    def belongings(self):
        v = self.home.depth / 2 - 0.49
        if self.home.name == 'Barracks':
            # Padded sparring mitts drying behind the oiling kit.
            for u in (-0.23, 0.13):
                self.cup('Practice cuff', (u, v + 0.13, 0.79), 0.12, 0.22, 'rust', 0.10)
                self.cup('Wrist binding', (u, v + 0.13, 0.77), 0.128, 0.06, 'linen')
                self.crystal('Knuckle pad', (u, v + 0.13, 1.01), (0.16, 0.15, 0.19), 'ochre')
                self.crystal('Thumb guard', (u - 0.10, v, 0.94), (0.08, 0.08, 0.12), 'rust')
        elif self.home.name == 'Family':
            for i, cloth in enumerate(('rust', 'linen', 'teal')):
                self.block(
                    'Folded shawl',
                    (-0.07, v, 0.735 + 0.11 * i),
                    (0.49 - i * 0.03, 0.41, 0.11),
                    cloth,
                )
        elif self.home.name in ('Orla', 'Keeper'):
            cloth = 'violet' if self.home.name == 'Orla' else 'teal'
            u = 0.19 if self.home.name == 'Orla' else -0.43
            height = 0.68 if self.home.name != 'Keeper' else 0.90
            if self.home.name == 'Keeper':
                # Hang the satchel above the spare optics.
                self.block('Bag hook', (u, v + 0.20, 1.55), (0.07, 0.40, 0.07), 'alloy')
                for side in (-1, 1):
                    self.beam('Sling', (u, v, 1.55), (u + side * 0.21, v, 1.24), 0.045, 'linen')
            self.block('Satchel', (u, v, height + 0.18), (0.51, 0.32, 0.36), cloth)
            self.block('Foldover flap', (u, v - 0.17, height + 0.29), (0.51, 0.04, 0.17), 'linen')
            for side in (-1, 1):
                self.block(
                    'Bag strap',
                    (u + side * 0.15, v - 0.20, height + 0.22),
                    (0.055, 0.025, 0.24),
                    'frame',
                )

    def family(self):
        front = -self.home.depth / 2
        # Cantilever the porch above the family route through the doorway.
        self.block('Porch', (0, front - 0.68, 2.76), (5.5, 1.6, 0.2), 'rust', solid=True)
        for u in (-2.55, -1.32, 1.32, 2.55):
            self.block('Porch rib', (u, front - 0.7, 2.88), (0.14, 1.62, 0.12), 'linen')
            self.block('Porch clasp', (u, front - 1.49, 2.77), (0.16, 0.1, 0.32), 'alloy')
        for side in (-1, 1):
            u = side * 2.45
            self.beam('Porch brace', (u, front, 1.96), (u, front - 1.27, 2.7), 0.15, 'frame')
            self.block(
                'Harness rail',
                (u * 0.76, front - 0.1, 1.82),
                (1.34, 0.21, 0.11),
                'ochre',
                solid=True,
            )
            for i in range(3):
                strap = side * (1.41 + 0.41 * i)
                self.block('Harness', (strap, front - 0.11, 1.42), (0.19, 0.12, 0.82), 'rust')
                self.block('Harness clasp', (strap, front - 0.18, 1.2), (0.22, 0.05, 0.16), 'linen')

        self.beam('Tack rail', (-1.45, 3.16, 1.35), (1.45, 3.16, 1.35), 0.095, 'frame')
        for i, u in enumerate((-0.98, -0.31, 0.36)):
            self.beam(
                f'Vellik harness strap {i}', (u, 3.12, 1.35), (u - 0.14, 3.00, 0.88), 0.075, 'rust'
            )
            self.crystal(
                f'Crossing marker {i}', (u + 0.21, 3.05, 1.72), (0.12, 0.065, 0.17), 'teal'
            )

    def workshop(self):
        top = self.home.crown
        # Staggered heat exchangers share a single roof plenum.
        self.block('Plenum', (0.25, -0.28, top + 0.15), (2.18, 1.46, 0.32), 'frame', solid=True)
        for u, height in ((-0.24, 0.9), (0.74, 1.65)):
            self.block(
                'Exhaust',
                (u, -0.28, top + 0.3 + height / 2),
                (0.65, 0.78, height),
                'ochre',
                solid=True,
            )
            for offset in (0, 0.23, 0.46):
                self.block(
                    'Cooling fin', (u, -0.28, top + height + offset), (0.86, 1.01, 0.12), 'frame'
                )
            self.block('Vent', (u, -0.28, top + height + 0.32), (0.57, 0.7, 0.14), 'amber')
        self.beam(
            'Duct',
            (0.74, -1.35, top + 0.1),
            (1.86, -self.home.depth / 2, self.home.shoulder),
            0.4,
            'ochre',
        )
        self.block('Intake', (0.74, -1.12, top + 0.12), (0.61, 0.73, 0.37), 'lining', solid=True)

        self.block('inspection bench', (2.18, 0.63, 0.47), (0.86, 1.91, 0.94), 'lining', solid=True)
        self.block('inspection surface', (2.12, 0.62, 0.98), (0.73, 1.60, 0.082), 'frame')
        self.lens_repair()

    def lens_repair(self):
        # Open optical assembly in a bench jig, with its cover laid alongside.
        self.block('Bench jig', (2.12, 0.42, 1.061), (0.64, 0.94, 0.08), 'alloy')
        for u in (1.88, 2.36):
            self.block('Split casing', (u, 0.42, 1.22), (0.12, 0.88, 0.24), 'ochre')
        for i in range(4):
            v = 0.12 + i * 0.20
            ring = self.cup('Optic collar', (2.12, v, 1.28), 0.18, 0.09, 'lining')
            ring.rotation_euler = (math.pi / 2, 0, self.angle)
            lens = self.cup('Exposed glass', (2.12, v, 1.28), 0.13, 0.10, 'teal')
            lens.rotation_euler = ring.rotation_euler
        self.block('Detached cover', (2.12, 1.15, 1.061), (0.61, 0.39, 0.08), 'ochre')
        for u in (1.93, 2.12, 2.31):
            self.block('Cover vent', (u, 1.15, 1.11), (0.07, 0.28, 0.02), 'frame')

    def orla(self):
        top = self.home.crown
        # A low hood shields the hearth louvres from the wind.
        self.block(
            'Hearth hood', (-0.56, -0.55, top + 0.78), (2.18, 1.41, 0.19), 'violet', solid=True
        )
        self.block(
            'Hearth vent', (-0.56, -0.55, top + 0.35), (1.68, 1.02, 0.72), 'frame', solid=True
        )
        for height in (0.21, 0.49):
            self.block('Hearth louvre', (-0.56, -0.55, top + height), (1.72, 1.06, 0.095), 'amber')
        for u in (-1.33, 0.21):
            self.block('Hood support', (u, -1.09, top + 0.36), (0.15, 0.12, 0.72), 'violet')

        self.block(
            'Woven wall hanging', (1.45, 2.66, 1.46), (0.91, 0.055, 1.07), 'violet', angle=-0.46
        )
        for i in range(4):
            self.beam(
                f'Chime tine {i}',
                (1.69 + i * 0.16, -0.95, 2.55),
                (1.72 + i * 0.16, -0.95, 2.30 - i * 0.08),
                0.052,
                'linen',
            )
        self.cup('Fired basalt cup', (-0.33, 2.26, 0.78), 0.097, 0.20, 'teal', 0.12)
        self.cup('Fired stone saucer', (-0.33, 2.26, 0.69), 0.17, 0.028, 'ochre')

    def keeper(self):
        # A bank of beacon optics above the narrow hatch.
        top = self.home.crown
        self.block('Lens cradle', (0.20, -0.32, top + 0.19), (1.69, 0.57, 0.4), 'alloy', solid=True)
        for i in (-1, 0, 1):
            u = 0.20 + i * 0.53
            height = top + (0.93 if i == 0 else 0.55)
            self.block(
                'Lens mount',
                (u, -0.32, (top + height) / 2),
                (0.2, 0.32, height - top),
                'frame',
                solid=True,
            )
            housing = self.cup('Lens rim', (u, -0.32, height), 0.34, 0.46, 'alloy', 0.29)
            housing.rotation_euler = (math.pi / 2, 0, self.angle)
            self.crystal('Lens', (u, -0.55, height), (0.22, 0.12, 0.22), 'blue')

        for i in range(3):
            self.cup(
                f'Spare beacon lens housing {i}',
                (-0.50 + i * 0.34, 1.61, 0.75),
                0.125,
                0.16,
                'frame',
                0.10,
            )
            self.crystal(
                f'Spare beacon lens {i}',
                (-0.50 + i * 0.34, 1.61, 0.83),
                (0.105, 0.105, 0.041),
                'blue',
            )
        self.block('Faded relay relief', (0.75, 2.10, 1.63), (0.72, 0.11, 0.62), 'basalt')
        self.beam('Relief inlay', (0.75, 2.03, 1.39), (0.75, 2.03, 1.89), 0.049, 'teal')

    def barracks(self):
        front = -self.home.depth / 2
        for side in (-1, 1):
            u = side * 1.95
            self.block(
                'Guard plate', (u, front - 0.08, 1.56), (1.76, 0.2, 2.94), 'frame', solid=True
            )
            for edge in (-0.67, 0.67):
                self.block(
                    'Armour rib',
                    (u + edge, front - 0.2, 1.73),
                    (0.32, 0.21, 3.28),
                    'lining',
                    solid=True,
                )
            for height in (0.45, 2.65):
                self.block('Armour band', (u, front - 0.21, height), (1.68, 0.19, 0.35), 'lining')
            for offset in (-0.27, 0.27):
                self.block(
                    'Watch pike', (u + offset, front - 0.22, 1.36), (0.075, 0.07, 1.52), 'ochre'
                )
                self.crystal(
                    'Pike head', (u + offset, front - 0.24, 2.14), (0.17, 0.09, 0.31), 'alloy'
                )
            self.block('Pike retainer', (u, front - 0.27, 1.26), (1.15, 0.08, 0.12), 'lining')

        # Side-wall rail beside the hatch. Each fork holds the grip, so even
        # the short blade sits at the same reach as the two polearms.
        self.block(
            'Weapon rack backplate', (-3.13, -2.15, 1.13), (0.18, 1.68, 1.60), 'lining', solid=True
        )
        self.block('Weapon rack rail', (-3.01, -2.15, 0.82), (0.10, 1.62, 0.12), 'frame')
        for i, v in enumerate((-2.55, -1.75)):
            for edge in (-0.066, 0.066):
                self.block(
                    f'Weapon rack grip jaw {i}',
                    (-2.94, v + edge, 0.82),
                    (0.18, 0.054, 0.08),
                    'ochre',
                )
        # The ceiling strips have matching point lights in light_homes.
        for label, u, v in [('Watch', -2.72, -2.15), ('Bunk', 1.34, 1.52)]:
            self.beam(f'{label} lamp hanger', (u, v, 3.64), (u, v, 2.91), 0.08, 'frame')
            self.block(f'{label} lamp hood', (u, v, 2.90), (0.44, 1.02, 0.14), 'frame')
            self.block(f'{label} lamp diffuser', (u, v, 2.80), (0.32, 0.87, 0.08), 'work light')
        self.block('Repair kit', (0.10, 2.81, 0.76), (0.62, 0.25, 0.16), 'teal')
        self.cup('Oiling pot', (-0.49, 2.75, 0.77), 0.125, 0.18, 'ochre', 0.094)


def build():
    palette = {
        'shell': bpy.data.materials['Ceramic shell'],
        'basalt': bpy.data.materials['Basalt'],
        'amber': bpy.data.materials['Amber habitation'],
        'blue': bpy.data.materials['Trail phosphor'],
        'alloy': bpy.data.materials.get('Village pale alloy')
        or material('Village pale alloy', (0.43, 0.5, 0.51), emission=0.055, metal=0.38),
        'work light': bpy.data.materials.get('Barracks amber glass')
        or material('Barracks amber glass', (0.94, 0.53, 0.22), emission=1.25),
    }
    for name, color, metal in (
        ('lining', (0.125, 0.153, 0.17), 0.28),
        ('deck', (0.074, 0.086, 0.093), 0.16),
        ('frame', (0.054, 0.067, 0.082), 0.56),
        ('mattress', (0.124, 0.148, 0.166), 0.0),
        ('linen', (0.34, 0.33, 0.26), 0.0),
        ('rust', (0.28, 0.10, 0.064), 0.0),
        ('ochre', (0.33, 0.245, 0.111), 0.10),
        ('violet', (0.205, 0.11, 0.235), 0.0),
        ('teal', (0.075, 0.208, 0.212), 0.25),
    ):
        key = f'Village {name}'
        palette[name] = bpy.data.materials.get(key) or material(key, color, metal=metal)
    for home in HOMES:
        shelter = Shelter(home, palette)
        shelter.shell()
        shelter.siding()
        shelter.furnish()
    workshop = Shelter(HOMES[1], palette)
    # A low side lamp marks the turn from the parking road into the courtyard.
    workshop.cup('Approach lamp pedestal', (-4.60, -1.30, 0.43), 0.13, 1.05, 'frame', 0.075)
    workshop.crystal('Approach lamp glass', (-4.60, -1.30, 1.10), (0.115, 0.115, 0.21), 'amber')
    facets.bevel_trim(TRIM)
