"""Procedural Blender art for the body markings that identify named Plutonians.

Each marking is authored in character rest space (Z up, facing -Y), then
converted into the exported `spine` bone rest frame so an identity local
transform mounts it on the animated bone. Markings sit outside the armour or
mantle they dress and leave the holsters and head free. The shoulder cape is
draped to clear the arm swing sampled through `Idle`, `Walk`, and `Run` only;
attack clips are not fitted, so raised arms may poke through it there.
"""

import math
from itertools import pairwise, product
from pathlib import Path

import bpy
from asset_helpers import material
from background_armor import BODY_GARMENTS, curved_arc_plate, frustum_shell
from background_gear import solid_mesh
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from musket import chamfered_plate

SHOULDER_BAND = 'marking_shoulder_band'
CENTRE_STRIPE = 'marking_centre_stripe'
HIGH_COLLAR = 'marking_high_collar'
TORSO_WRAP = 'marking_torso_wrap'

# Canonical tintable material name checked by `plutonian-assets` and tinted at
# runtime by the appearance binder.
PRIMARY_MATERIAL_NAME = 'Identity marking'

# A faint light of its own keeps the shape readable where no lamp reaches,
# while staying far dimmer than the eyes and horn lights.
PRIMARY_GLOW = 0.16

ROOT = Path(__file__).resolve().parents[2]

# A draped marking holds one mesh per garment under these node names, and the
# game shows the one that matches the worn body item.
FIT_PREFIX = 'Fit '
BARE_FIT = 'bare'
SWING_CLIPS = ('Idle', 'Walk', 'Run')

# Metres in rest space.
CLEARANCE = 0.022
NECK_RADIUS = 0.20
DRAPE_TOP = 1.45
DRAPE_STEP = 0.01
DRAPE_TOP_SAMPLES = 35
DRAPE_REACH = 1.5
BINDING_DEPTH = 0.030

CAPE_FACETS = 20
CAPE_SIDE_HEM = 1.14
CAPE_DIP = 0.08

STRIPE_HEM = 0.70
STRIPE_POINT = 0.045
STRIPE_COLUMNS = (-0.095, -0.070, 0.0, 0.070, 0.095)


def marking_materials():
    """Return the pale tintable surface and the dark binding that edges it."""
    primary = material(PRIMARY_MATERIAL_NAME, (0.62, 0.60, 0.54), PRIMARY_GLOW, roughness=0.82)
    trim = material('Marking binding', (0.045, 0.055, 0.075), metal=0.2, roughness=0.7)
    return primary, trim


def character_garments():
    """Return the bare torso, swinging arms, and spine head in rest space.

    The torso and arms are posed triangle soups. The torso covers the neutral
    and broad builds together, since one bare fit serves every build. Arms are
    sampled through the everyday clips relative to the spine, so a piece draped
    over the shoulders clears their swing. The spine head is the rig's own, so
    worn garments are returned to rest space by the same frame the bare body
    was measured in, wherever a rig edit moves it.
    """
    path = ROOT / 'art/plutonian.blend'
    with bpy.data.libraries.load(str(path)) as (source, target):
        target.objects = source.objects
        target.actions = [name for name in source.actions if name in SWING_CLIPS]
    loaded = [obj for obj in target.objects if obj is not None]
    for obj in loaded:
        bpy.context.scene.collection.objects.link(obj)
    rig = next(obj for obj in loaded if obj.type == 'ARMATURE')
    if not rig.animation_data:
        rig.animation_data_create()
    rig.animation_data.action = None
    spine_head = rig.data.bones['spine'].head_local.copy()
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    parts = [obj for obj in loaded if obj.type == 'MESH']
    torso = [obj for obj in parts if obj.name.split('.')[0] in ('Torso', 'Mantle', 'Chest rune')]
    arms = [obj for obj in parts if obj.name.split('.')[0] == 'Arm']

    def select_build(name):
        for obj in parts:
            if obj.data.shape_keys:
                for key in obj.data.shape_keys.key_blocks[1:]:
                    key.value = float(key.name == name)
        bpy.context.view_layer.update()

    body, swing = [], []
    for build in (None, 'Broad'):
        select_build(build)
        body.append(surface(torso))
    rest = rig.data.bones['spine'].matrix_local
    for action in target.actions:
        rig.animation_data.action = action
        start, end = (int(frame) for frame in action.frame_range)
        for frame in range(start, end + 1, 3):
            bpy.context.scene.frame_set(frame)
            to_rest = rest @ rig.pose.bones['spine'].matrix.inverted()
            swing.append(surface(arms, to_rest @ rig.matrix_world.inverted()))
    discard(loaded)
    return body, swing, spine_head


def garment_surface(name, spine_head):
    """Return one worn body garment in rest space, re-based by the rig's spine head."""
    with bpy.data.libraries.load(str(ROOT / 'art' / f'{name}.blend')) as (source, target):
        target.objects = source.objects
    loaded = [obj for obj in target.objects if obj is not None]
    for obj in loaded:
        bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    tree = surface([obj for obj in loaded if obj.type == 'MESH'], Matrix.Translation(spine_head))
    discard(loaded)
    return tree


def surface(objects, frame=None):
    """World-space triangles of evaluated meshes, optionally moved by a frame."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    vertices, polygons = [], []
    for obj in objects:
        evaluated = obj.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        matrix = (frame or Matrix.Identity(4)) @ evaluated.matrix_world
        base = len(vertices)
        vertices += [matrix @ vertex.co for vertex in mesh.vertices]
        polygons += [[base + index for index in polygon.vertices] for polygon in mesh.polygons]
        evaluated.to_mesh_clear()
    return BVHTree.FromPolygons(vertices, polygons)


def discard(objects):
    """Remove loaded reference objects and the data only they used."""
    for obj in objects:
        bpy.data.objects.remove(obj)
    bpy.data.orphans_purge(do_local_ids=True, do_linked_ids=True, do_recursive=True)


def drape(trees, origin, directions, hem, levels):
    """Hang taut cloth over the furthest surface in any of `directions`, from the neck to `hem`.

    Returns (reach, height) points evenly spaced along the cloth. It bridges
    hollows instead of following them, and falls straight below the widest point.
    """
    points = []
    for tree, outward in product(trees, directions):
        for step in range(round((DRAPE_TOP - hem) / DRAPE_STEP) + 1):
            z = hem + step * DRAPE_STEP
            start = origin + outward * DRAPE_REACH + Vector((0, 0, z))
            hit = tree.ray_cast(start, -outward, DRAPE_REACH - NECK_RADIUS)
            if hit[0] is not None:
                points.append((DRAPE_REACH - hit[3] + CLEARANCE, z))
        # From above, find where the cloth leaves the neck and what rises
        # behind the silhouette, such as a hood or the inner shoulder.
        for step in range(DRAPE_TOP_SAMPLES):
            reach = NECK_RADIUS + step * DRAPE_STEP
            start = origin + outward * reach + Vector((0, 0, DRAPE_TOP))
            hit = tree.ray_cast(start, Vector((0, 0, -1)), DRAPE_TOP - hem)
            if hit[0] is not None:
                points.append((reach, hit[0].z + CLEARANCE))
    chain = []
    for point in sorted(points):
        while chain and (
            chain[-1][0] == point[0]
            or (
                len(chain) > 1
                and (chain[-1][0] - chain[-2][0]) * (point[1] - chain[-2][1])
                >= (chain[-1][1] - chain[-2][1]) * (point[0] - chain[-2][0])
            )
        ):
            if chain[-1][0] == point[0] and chain[-1][1] >= point[1]:
                break
            chain.pop()
        else:
            chain.append(point)
    chain.append((chain[-1][0], hem))

    lengths = [math.dist(a, b) for a, b in pairwise(chain)]
    total = sum(lengths)
    result = []
    for level in range(levels):
        left = total * level / (levels - 1)
        for (a, b), length in zip(pairwise(chain), lengths):
            if left <= length + 1e-9:
                t = left / length if length else 0.0
                result.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
                break
            left -= length
    return result


def cloth_sheet(name, grid, thickness, materials, material_of, closed):
    """Thicken a (row, column) grid of (point, outward) pairs into one closed solid."""
    rows, columns = len(grid), len(grid[0])
    vertices = [
        tuple(point + outward * offset)
        for offset in (0.0, -thickness)
        for row in grid
        for point, outward in row
    ]
    inner = rows * columns
    faces, slots = [], []

    def add(face, slot):
        faces.append(face)
        slots.append(slot)

    spans = columns if closed else columns - 1
    for row in range(rows - 1):
        for column in range(spans):
            beside = (column + 1) % columns
            a, b = row * columns + column, row * columns + beside
            c, d = a + columns, b + columns
            slot = material_of(row, column)
            add((a, b, d, c), slot)
            add((inner + a, inner + c, inner + d, inner + b), slot)
        if not closed:
            for a in (row * columns, row * columns + columns - 1):
                add((a, a + columns, inner + a + columns, inner + a), 1)
    for row in (0, rows - 1):
        for column in range(spans):
            a, b = row * columns + column, row * columns + (column + 1) % columns
            add((a, b, inner + b, inner + a), 1)
    return solid_mesh(name, vertices, faces, materials, slots)


def shoulder_band(trees, swing, materials):
    """Short pale shoulder cape with a bound hem that dips front and back."""
    levels = 9

    def facing(step):
        angle = math.tau * step / CAPE_FACETS
        return Vector((math.cos(angle), math.sin(angle), 0))

    chains = []
    for step in range(CAPE_FACETS):
        hem = CAPE_SIDE_HEM - CAPE_DIP * abs(facing(step).y) ** 3
        # Each facet also clears what lies between it and its neighbours.
        directions = [facing(step + part) for part in (-0.5, -0.25, 0, 0.25, 0.5)]
        chains.append(drape([*trees, *swing], Vector(), directions, hem, levels))
    grid = []
    for level in range(levels):
        row = []
        for step in range(CAPE_FACETS):
            outward = facing(step)
            # Ease between neighbours so hard armour corners do not crease the cloth.
            near = [chains[(step + side) % CAPE_FACETS][level] for side in (-1, 0, 1)]
            reach = max(near[1][0], sum(point[0] for point in near) / 3)
            height = max(near[1][1], sum(point[1] for point in near) / 3)
            row.append((outward * reach + Vector((0, 0, height)), outward))
        grid.append(row)
    bound_hem(grid)
    last = len(grid) - 2
    return cloth_sheet(
        'Cape', grid, 0.014, materials, lambda row, _: int(row in (0, last)), closed=True
    )


def bound_hem(grid):
    """Split the lowest row so a binding of constant depth edges the hem."""
    above, hem = grid[-2], grid[-1]
    split = []
    for (high, outward), (low, _) in zip(above, hem):
        rise = high - low
        split.append((low + rise * min(0.5, BINDING_DEPTH / rise.length), outward))
    grid.insert(-1, split)


def centre_stripe(trees, _swing, materials):
    """Pale stole panels hanging from the neck down the chest and back, bound in dark cloth."""
    panels = []
    for side in (-1, 1):
        outward = Vector((0, side, 0))
        columns = []
        for across in STRIPE_COLUMNS:
            chain = drape(trees, Vector((across, 0, 0)), [outward], STRIPE_HEM, 9)
            columns.append(chain)
        grid = []
        for level in range(9):
            # Widen towards the hem, which ends in a shallow point.
            fall = level / 8
            row = []
            for across, chain in zip(STRIPE_COLUMNS, columns):
                reach, height = chain[level]
                if level == 8:
                    height -= STRIPE_POINT * (1 - abs(across) / STRIPE_COLUMNS[-1])
                spread = across * (0.78 + 0.32 * fall)
                row.append((Vector((spread, side * reach, height)), outward))
            grid.append(row)
        bound_hem(grid)
        last, edge = len(grid) - 2, len(STRIPE_COLUMNS) - 2
        panels.append(
            cloth_sheet(
                'Stripe',
                grid,
                0.016,
                materials,
                lambda row, column, last=last, edge=edge: int(row == last or column in (0, edge)),
                closed=False,
            )
        )
    return panels


def flared_collar(name, sections, thickness, start_deg, end_deg, mat, steps=12):
    """Build an open standing collar through (height, x radius, y radius) sections."""
    vertices = []
    for z, rx, ry in sections:
        for inset in (thickness, 0.0):
            for step in range(steps + 1):
                angle = math.radians(start_deg + (end_deg - start_deg) * step / steps)
                vertices.append(((rx - inset) * math.cos(angle), (ry - inset) * math.sin(angle), z))
    n = steps + 1
    top = 2 * n * (len(sections) - 1)
    faces = []
    for level in range(len(sections) - 1):
        low = 2 * n * level
        high = low + 2 * n
        for i in range(steps):
            faces.append((low + n + i, low + n + i + 1, high + n + i + 1, high + n + i))
            faces.append((low + i, high + i, high + i + 1, low + i + 1))
        faces.append((low, low + n, high + n, high))
        faces.append((low + steps, high + steps, high + n + steps, low + n + steps))
    for i in range(steps):
        faces.append((i, i + 1, n + i + 1, n + i))
        faces.append((top + i, top + n + i, top + n + i + 1, top + i + 1))
    return solid_mesh(name, vertices, faces, [mat])


def high_collar():
    """Tall pale collar standing open at the face and closed behind the head.

    The lower sections rise through the narrow gap between the swinging upper
    arms and the skull, so the collar flares only above the shoulder tops.
    """
    cloth, trim = marking_materials()
    flared_collar(
        'Standing collar',
        [(1.18, 0.270, 0.29), (1.30, 0.318, 0.32), (1.38, 0.380, 0.34), (1.72, 0.55, 0.40)],
        0.012,
        -32,
        212,
        cloth,
    )
    curved_arc_plate(
        'Collar binding', 1.165, 1.21, 0.250, 0.278, -36, 216, trim, steps=12, ry_scale=1.08
    )


def torso_wrap():
    """Wide pale work wrap around the waist with a long front fall."""
    cloth, trim = marking_materials()
    frustum_shell('Work wrap', 0.70, 1.02, 0.430, 0.425, 0.365, 0.360, cloth)
    frustum_shell('Wrap tie', 0.835, 0.885, 0.420, 0.415, 0.410, 0.405, trim)
    # The fall widens the outline below the hem from the front and the rear.
    for y in (-0.425, 0.425):
        chamfered_plate('Wrap fall', (0, y, 0.60), (0.40, 0.028, 0.30), cloth, 0.010)


BUILDERS = {
    HIGH_COLLAR: high_collar,
    TORSO_WRAP: torso_wrap,
}
# These follow the body closely, so each is fitted to every garment.
DRAPED_BUILDERS = {
    SHOULDER_BAND: shoulder_band,
    CENTRE_STRIPE: centre_stripe,
}
NAMES = (*DRAPED_BUILDERS, *BUILDERS)


def build_fits(builder):
    """Build a draped marking over the bare body and over every body garment."""
    body, swing, spine_head = character_garments()
    fits = {BARE_FIT: body}
    # The cloak still shows around the shorter garments.
    fits |= {name: [*body, garment_surface(name, spine_head)] for name in BODY_GARMENTS}
    # Made only now, because discarding the references purges unused materials.
    materials = list(marking_materials())
    for name, trees in fits.items():
        pieces = builder(trees, swing, materials)
        pieces = pieces if isinstance(pieces, list) else [pieces]
        if len(pieces) > 1:
            with bpy.context.temp_override(
                active_object=pieces[0], selected_editable_objects=pieces
            ):
                bpy.ops.object.join()
        pieces[0].name = f'{FIT_PREFIX}{name}'
        # The game names each primitive after its mesh, so only the node may read as a fit.
        pieces[0].data.name = f'Cloth {name}'


def build(name, spine_frame):
    """Build one marking in character rest space and convert it into the `spine` frame."""
    if name in DRAPED_BUILDERS:
        build_fits(DRAPED_BUILDERS[name])
    else:
        BUILDERS[name]()
    bpy.context.view_layer.update()
    frame = Matrix(spine_frame)
    for obj in list(bpy.context.scene.objects):
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['marking_bone'] = 'spine'
    bpy.context.scene['marking_style'] = name
    bpy.context.view_layer.update()
