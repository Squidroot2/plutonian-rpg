"""Procedural Blender art for the body markings that identify named Plutonians.

Each marking is authored in character rest space (Z up, facing -Y), then
converted into the exported `spine` bone rest frame so an identity local
transform mounts it on the animated bone. Markings sit outside the armour or
mantle they dress and leave the arms, holsters, and head free.
"""

import math

import bpy
from asset_helpers import box, material
from background_armor import curved_arc_plate, frustum_shell
from background_gear import solid_mesh
from mathutils import Matrix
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


def marking_materials():
    """Return the pale tintable surface and the dark binding that edges it."""
    primary = material(PRIMARY_MATERIAL_NAME, (0.62, 0.60, 0.54), PRIMARY_GLOW, roughness=0.82)
    trim = material('Marking binding', (0.045, 0.055, 0.075), metal=0.2, roughness=0.7)
    return primary, trim


def shoulder_band():
    """Broad pale yoke over both pauldrons, closed by level bands front and back."""
    cloth, trim = marking_materials()
    for side in (-1, 1):
        cap = chamfered_plate('Yoke cap', (side * 0.36, 0, 1.35), (0.36, 0.78, 0.05), cloth, 0.016)
        cap.rotation_euler.y = side * 0.14
        chamfered_plate(
            'Yoke outer edge', (side * 0.525, 0, 1.285), (0.035, 0.72, 0.05), trim, 0.010
        )
    for y, tag in ((-0.375, 'front'), (0.375, 'rear')):
        chamfered_plate(f'Band {tag}', (0, y, 1.275), (1.06, 0.05, 0.15), cloth, 0.014)
        box(f'Band binding {tag}', (0, y, 1.189), (1.02, 0.040, 0.022), trim)


def centre_stripe():
    """Narrow pale tabard hanging down the centre of the chest and back."""
    cloth, trim = marking_materials()
    for y, tag in ((-0.462, 'front'), (0.372, 'rear')):
        chamfered_plate(f'Stripe {tag}', (0, y, 0.93), (0.155, 0.026, 0.72), cloth, 0.010)
        for side in (-1, 1):
            box(f'Stripe binding {tag}', (side * 0.086, y, 0.93), (0.018, 0.030, 0.72), trim)
        # A dark weight keeps the hanging end square.
        box(f'Stripe weight {tag}', (0, y, 0.555), (0.19, 0.034, 0.035), trim)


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
    SHOULDER_BAND: shoulder_band,
    CENTRE_STRIPE: centre_stripe,
    HIGH_COLLAR: high_collar,
    TORSO_WRAP: torso_wrap,
}
NAMES = tuple(BUILDERS)


def build(name, spine_frame):
    """Build one marking in character rest space and convert it into the `spine` frame."""
    BUILDERS[name]()
    bpy.context.view_layer.update()
    frame = Matrix(spine_frame)
    for obj in list(bpy.context.scene.objects):
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['marking_bone'] = 'spine'
    bpy.context.scene['marking_style'] = name
    bpy.context.view_layer.update()
