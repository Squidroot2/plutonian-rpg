"""Procedural art for Ilo's belt lantern and its rig attachment mount."""

import math

import bpy
from asset_helpers import box, ico, material
from mathutils import Vector
from musket import chamfered_plate

NAME = 'ilos_lantern'
MOUNT_BONE = 'lantern_belt'
GLASS_NODE = 'Lantern glass'
# Front-left hip on the waist belt: clear of rear hip/pistol/back holsters,
# front belt clasps (|x| <= 0.08), heavy armor hip skirt (|x| <= 0.17),
# and the swinging left arm (x >= 0.34, y ~ 0.0).
MOUNT_POS = Vector((0.25, -0.37, 0.78))


def add_mount(rig):
    """Add the non-deforming belt mount bone for Ilo's lantern under `spine`."""
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    mount = bones.get(MOUNT_BONE) or bones.new(MOUNT_BONE)
    mount.parent = bones['spine']
    mount.head = MOUNT_POS
    mount.tail = MOUNT_POS + Vector((0.0, 0.0, 0.12))
    mount.roll = 0.0
    mount.use_deform = False
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.context.view_layer.update()


def model():
    """Author Ilo's lantern upright in character space hanging from `MOUNT_POS`.

    The clasp sits at `MOUNT_POS` (the belt mount origin) and the body hangs
    downward to `z = MOUNT_POS.z - 0.21`. The faceted lens core is named
    `Lantern glass` so gameplay swaps between dark unlit glass and glowing
    warm amber glass.
    """
    basalt = material('Lantern basalt', (0.068, 0.086, 0.115), roughness=0.78)
    bronze = material('Lantern bronze', (0.24, 0.18, 0.13), metal=0.45, roughness=0.46)
    alloy = material('Lantern alloy', (0.20, 0.26, 0.30), metal=0.52, roughness=0.38)
    dark_glass = material('Lantern dark glass', (0.032, 0.036, 0.042), roughness=0.18)

    cx, cy, top_z = MOUNT_POS.x, MOUNT_POS.y, MOUNT_POS.z

    # Belt clip and swivel bail loop at the mount origin.
    chamfered_plate(
        'Lantern belt clip', (cx, cy + 0.015, top_z + 0.012), (0.044, 0.026, 0.056), alloy, 0.006
    )
    box('Lantern bail stem', (cx, cy, top_z - 0.018), (0.022, 0.022, 0.036), bronze)

    # Stepped hexagonal basalt cap with heat-vent collar.
    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=0.056, radius2=0.030, depth=0.036, location=(cx, cy, top_z - 0.048)
    )
    cap = bpy.context.active_object
    cap.name = 'Lantern cap'
    cap.data.materials.append(basalt)

    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=0.062, radius2=0.058, depth=0.016, location=(cx, cy, top_z - 0.072)
    )
    upper_ring = bpy.context.active_object
    upper_ring.name = 'Lantern upper ring'
    upper_ring.data.materials.append(bronze)

    # Faceted amber glass core — kept as its own named node for runtime lit/dark swap.
    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=0.046, radius2=0.046, depth=0.086, location=(cx, cy, top_z - 0.120)
    )
    glass = bpy.context.active_object
    glass.name = GLASS_NODE
    glass.data.materials.append(dark_glass)

    # Four protective alloy cage ribs around the glass core.
    for index in range(4):
        angle = math.radians(45 + index * 90)
        rx = cx + math.cos(angle) * 0.055
        ry = cy + math.sin(angle) * 0.055
        rib = box(
            f'Lantern cage rib {index}', (rx, ry, top_z - 0.120), (0.013, 0.013, 0.098), alloy
        )
        rib.rotation_euler.z = angle

    # Lower collar, stepped basalt base housing, and side battery-cell latch.
    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=0.058, radius2=0.062, depth=0.016, location=(cx, cy, top_z - 0.168)
    )
    lower_ring = bpy.context.active_object
    lower_ring.name = 'Lantern lower ring'
    lower_ring.data.materials.append(bronze)

    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=0.044, radius2=0.056, depth=0.032, location=(cx, cy, top_z - 0.192)
    )
    base = bpy.context.active_object
    base.name = 'Lantern base'
    base.data.materials.append(basalt)

    # Battery-cell latch clasp on the outer front-left facet.
    chamfered_plate(
        'Lantern cell latch',
        (cx + 0.036, cy - 0.036, top_z - 0.184),
        (0.022, 0.018, 0.034),
        bronze,
        0.004,
    )
    ico('Lantern cell cap', (cx, cy, top_z - 0.208), (0.030, 0.030, 0.010), alloy, 1)
