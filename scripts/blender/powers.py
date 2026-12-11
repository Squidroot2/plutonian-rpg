"""Procedural art and cast animation data for Powers."""

import math
from itertools import pairwise

import bmesh
import bpy
from asset_helpers import cone, ico, material
from mathutils import Matrix, Vector
from musket import effect_group, key_effect
from scatter_pistol import crystal_materials, sliver

CAST_CLIP = 'PowerCast'
CAST_FRAMES = 24
HEAL_GLOW = 'heal_glow'
HEAL_GLOW_CLIP = 'HealGlow'
HEAL_GLOW_FRAMES = 18
BOLT = 'crystal_bolt'
BOLT_FLASH = 'crystal_bolt_flash'
BOLT_FLASH_CLIP = 'CrystalBoltFlash'
BOLT_FLASH_FRAMES = 8

# Hand targets in character meters (width, depth, height), then pitch, yaw, and roll in degrees.
# Side -1 is right (casting/release hand); side +1 is left (gathering/counterbalance hand).
START = (0.46, -0.16, 0.74, 18, 6, 6)
RIGHT_POSE = (
    (0, START),
    (6, (0.38, -0.42, 1.18, -14, -22, 18)),
    (12, (0.44, -0.35, 1.30, -24, -16, 22)),
    (16, (0.45, -0.30, 1.32, -26, -12, 24)),
    (18, (0.32, -0.60, 1.24, 0, 0, 0)),
    (20, (0.33, -0.57, 1.25, -4, 2, 0)),
    (24, START),
)
LEFT_POSE = (
    (0, START),
    (6, (0.38, -0.42, 1.14, -12, -22, 16)),
    (12, (0.36, -0.46, 1.18, -10, -26, 14)),
    (16, (0.36, -0.48, 1.19, -8, -24, 14)),
    (18, (0.54, -0.26, 1.06, 12, 24, -16)),
    (20, (0.55, -0.24, 1.04, 14, 26, -18)),
    (24, START),
)


def hand_pose(side, pose):
    width, depth, height, pitch, yaw, roll = pose
    rotation = (
        Matrix.Rotation(math.radians(side * yaw), 3, 'Z')
        @ Matrix.Rotation(math.radians(pitch), 3, 'X')
        @ Matrix.Rotation(math.radians(side * roll), 3, 'Y')
    )
    return Vector((side * width, depth, height)), rotation


def sample_track(keyframes, frame):
    (first, before), (last, after) = next(
        (a, b) for a, b in pairwise(keyframes) if a[0] <= frame <= b[0]
    )
    if frame == first:
        return before
    if frame == last:
        return after
    blend = (frame - first) / (last - first)
    blend = blend * blend * (3 - 2 * blend)
    return tuple(a + (b - a) * blend for a, b in zip(before, after))


def heal_glow():
    veil = material('Heal phosphor veil', (0.14, 0.82, 0.68), emission=2.4)
    veil.surface_render_method = 'BLENDED'
    veil.use_backface_culling = False
    veil.node_tree.nodes.get('Principled BSDF').inputs['Alpha'].default_value = 0.24
    band = material('Heal phosphor band', (0.20, 0.92, 0.74), emission=4.2)
    core = material('Heal phosphor core', (0.52, 1.0, 0.86), emission=5.6)

    action = bpy.data.actions.new(HEAL_GLOW_CLIP)
    shell = effect_group(action, 'CoreShell')
    motes = effect_group(action, 'Motes')

    aura = cone('Aura veil', (0, 0, 0.82), 0.52, 0.88, veil, top=0.40)
    bm = bmesh.new()
    bm.from_mesh(aura.data)
    caps = [face for face in bm.faces if len(face.verts) != 4]
    bmesh.ops.delete(bm, geom=caps, context='FACES_ONLY')
    bm.to_mesh(aura.data)
    bm.free()
    aura.data.update()
    aura.parent = shell

    for z, radius, tilt in [(0.56, 0.50, 0.105), (1.04, 0.44, -0.105)]:
        bpy.ops.mesh.primitive_torus_add(
            major_segments=8,
            minor_segments=4,
            major_radius=radius,
            minor_radius=0.024,
            location=(0, 0, z),
            rotation=(tilt, tilt * 0.5, 0),
        )
        ring = bpy.context.object
        ring.name = 'Aura band'
        ring.data.materials.append(band)
        ring.parent = shell

    mote_specs = [
        (0.0, 0.54, 0.58, (0.030, 0.030, 0.078), True),
        (0.78, 0.58, 1.04, (0.026, 0.026, 0.068), False),
        (1.62, 0.50, 0.74, (0.032, 0.032, 0.082), True),
        (2.40, 0.62, 1.30, (0.024, 0.024, 0.064), False),
        (3.15, 0.52, 0.48, (0.028, 0.028, 0.074), True),
        (3.98, 0.60, 1.18, (0.030, 0.030, 0.078), False),
        (4.76, 0.55, 0.86, (0.026, 0.026, 0.070), True),
        (5.54, 0.64, 1.44, (0.024, 0.024, 0.062), False),
    ]
    for angle, radius, z, scale, bright in mote_specs:
        pos = (math.cos(angle) * radius, math.sin(angle) * radius, z)
        mote = ico('Heal mote', pos, scale, core if bright else band, subdivisions=1)
        mote.parent = motes

    key_effect(
        shell,
        [
            (0, 0, -0.08, 0.42),
            (4, 0, 0.04, 1.0),
            (10, 0, 0.18, 0.92),
            (15, 0, 0.30, 0.48),
            (18, 0, 0.38, 0.0),
        ],
    )
    key_effect(
        motes,
        [
            (0, 0, -0.12, 0.20),
            (4, 0, 0.06, 1.0),
            (10, 0, 0.36, 0.95),
            (15, 0, 0.64, 0.45),
            (18, 0, 0.82, 0.0),
        ],
    )
    bpy.context.scene.frame_set(0)


def crystal_bolt():
    crystals = crystal_materials()
    sliver('Crystal bolt', (0, -0.04, 0), (0.092, 0.34, 0.096), crystals)
    sliver('Crystal wake', (0, 0.18, 0), (0.052, 0.22, 0.054), crystals)


def crystal_bolt_flash():
    crystals = crystal_materials()
    core_mat = material('Crystal flash core', (0.62, 0.96, 1.0), emission=5.8)

    action = bpy.data.actions.new(BOLT_FLASH_CLIP)
    flash = effect_group(action, 'FlashCore')
    sparks = effect_group(action, 'Sparks')

    ico(
        'Bolt flash core', (0, -0.06, 0), (0.058, 0.12, 0.058), core_mat, subdivisions=1
    ).parent = flash
    flare_angles = [(0, 0.56), (math.pi / 2, 0.56), (math.pi, 0.56), (3 * math.pi / 2, 0.56)]
    for roll, pitch in flare_angles:
        flare = cone('Crystal flare', (0, -0.09, 0), 0.028, 0.16, crystals[1], top=0.004)
        flare.rotation_euler = (math.pi / 2 + pitch * math.cos(roll), 0, pitch * math.sin(roll))
        flare.parent = flash

    spark_specs = [
        (0.35, 0.085, -0.05, (0.026, 0.082, 0.026)),
        (1.42, 0.115, -0.09, (0.024, 0.074, 0.024)),
        (2.55, 0.095, -0.04, (0.028, 0.086, 0.028)),
        (3.60, 0.125, -0.07, (0.022, 0.070, 0.022)),
        (4.65, 0.090, -0.10, (0.026, 0.080, 0.026)),
        (5.68, 0.110, -0.06, (0.024, 0.076, 0.024)),
    ]
    for angle, radius, y, size in spark_specs:
        x = math.cos(angle) * radius
        z = math.sin(angle) * radius
        splinter = sliver('Bolt spark', (x, y, z), size, crystals)
        splinter.rotation_euler = (z * 1.8, 0, -x * 1.8)
        splinter.parent = sparks

    key_effect(
        flash,
        [
            (0, 0, 0, 0.72),
            (1, 0.03, 0, 1.0),
            (3, 0.08, 0, 0.35),
            (4, 0.10, 0, 0.0),
            (8, 0.10, 0, 0.0),
        ],
    )
    key_effect(
        sparks,
        [
            (0, 0, 0, 0.30),
            (1, 0.04, 0, 0.90),
            (3, 0.14, 0.01, 1.0),
            (6, 0.24, 0.02, 0.45),
            (8, 0.30, 0.03, 0.0),
        ],
    )
    bpy.context.scene.frame_set(0)
