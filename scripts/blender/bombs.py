"""Build thrown bomb item/projectile meshes and detonation burst cues."""

import math

import bmesh
import bpy
from asset_helpers import cone, ico, material, save_export
from mathutils import Vector
from powers import aimed_sliver, rime_materials

NAMES = (
    'methane_bomb',
    'frost_bomb',
    'methane_bomb_burst',
    'frost_bomb_burst',
)


def _center_on_ground():
    """Apply transforms, center every mesh horizontally, and rest on z = 0."""
    bpy.context.view_layer.update()
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == 'MESH']
    if not meshes:
        raise ValueError('Cannot ground an empty scene')
    with bpy.context.temp_override(active_object=meshes[0], selected_editable_objects=meshes):
        bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    bpy.context.view_layer.update()
    world_verts = [obj.matrix_world @ v.co for obj in meshes for v in obj.data.vertices]
    min_x = min(v.x for v in world_verts)
    max_x = max(v.x for v in world_verts)
    min_y = min(v.y for v in world_verts)
    max_y = max(v.y for v in world_verts)
    min_z = min(v.z for v in world_verts)
    shift = Vector((-(min_x + max_x) * 0.5, -(min_y + max_y) * 0.5, -min_z))
    for obj in meshes:
        obj.location += shift
    bpy.context.view_layer.update()


def _cylinder(name, location, radius, height, mat, vertices=10):
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=vertices,
        radius=radius,
        depth=height,
        location=location,
    )
    obj = bpy.context.object
    obj.name = name
    obj.data.materials.append(mat)
    for poly in obj.data.polygons:
        poly.use_smooth = False
    return obj


def _methane_materials():
    """Salvaged dark alloy with warm amber-orange pressurized tholin-resin glow."""
    return (
        material('Bomb alloy', (0.14, 0.16, 0.19), metal=0.65, roughness=0.45),
        material('Bomb collar', (0.28, 0.30, 0.33), metal=0.75, roughness=0.35),
        material('Methane resin glow', (0.98, 0.44, 0.10), emission=4.2, roughness=0.25),
        material('Methane spark', (1.0, 0.82, 0.38), emission=6.0, roughness=0.2),
    )


def _frost_bomb_materials():
    """Taut dark-indigo gullet membrane strapped around luminous frost crystal."""
    return (
        material('Cryo membrane', (0.11, 0.17, 0.27), metal=0.08, roughness=0.72),
        material('Cryo clasp', (0.30, 0.35, 0.40), metal=0.70, roughness=0.38),
        rime_materials(),
    )


def build_methane_bomb():
    """Compact riveted canister with glowing amber tholin-resin vent band."""
    alloy, collar, glow, spark = _methane_materials()
    _cylinder('Canister lower', (0.0, 0.0, 0.055), 0.115, 0.11, alloy, vertices=10)
    _cylinder('Resin vent band', (0.0, 0.0, 0.145), 0.108, 0.075, glow, vertices=10)
    _cylinder('Canister upper', (0.0, 0.0, 0.225), 0.115, 0.09, alloy, vertices=10)
    # Protective vertical ribs across the glowing resin band.
    for index in range(4):
        angle = index * math.tau / 4 + math.pi / 4
        x = math.cos(angle) * 0.112
        y = math.sin(angle) * 0.112
        _cylinder('Canister rib', (x, y, 0.145), 0.016, 0.16, collar, vertices=6)
    # Top igniter cap and bright ember tip.
    _cylinder('Igniter collar', (0.0, 0.0, 0.285), 0.058, 0.042, collar, vertices=8)
    ico('Igniter spark', (0.0, 0.0, 0.320), (0.032, 0.032, 0.038), spark, subdivisions=1)
    _center_on_ground()
    save_export('methane_bomb')


def build_frost_bomb():
    """Membrane-wrapped cryo orb studded with pale luminous frost crystals."""
    membrane, clasp, rime = _frost_bomb_materials()
    ico('Cryo orb', (0.0, 0.0, 0.135), (0.115, 0.115, 0.115), membrane, subdivisions=2)
    # Crossed metal clasp bands around the orb.
    for rot_z in (0.0, math.pi / 2):
        bpy.ops.mesh.primitive_torus_add(
            major_segments=14,
            minor_segments=4,
            major_radius=0.118,
            minor_radius=0.012,
            location=(0.0, 0.0, 0.135),
            rotation=(math.pi / 2, 0.0, rot_z),
        )
        strap = bpy.context.object
        strap.name = 'Cryo strap'
        strap.data.materials.append(clasp)
    # Radiating frost crystal shards piercing out of the membrane.
    for index in range(6):
        angle = index * math.tau / 6
        z_tilt = 0.35 if index % 2 == 0 else -0.25
        direction = Vector((math.cos(angle), math.sin(angle), z_tilt)).normalized()
        aimed_sliver(
            'Frost shard',
            Vector((0.0, 0.0, 0.135)) + direction * 0.08,
            direction,
            (0.036, 0.095, 0.036),
            rime,
        )
    _cylinder('Cryo seal', (0.0, 0.0, 0.258), 0.046, 0.036, clasp, vertices=8)
    aimed_sliver(
        'Cryo crown shard',
        Vector((0.0, 0.0, 0.270)),
        Vector((0.0, 0.0, 1.0)),
        (0.034, 0.080, 0.034),
        rime,
    )
    _center_on_ground()
    save_export('frost_bomb')


def build_methane_bomb_burst():
    """Unit-radius amber-orange shockwave ring and blast flares, scaled in game."""
    _, _, glow, spark = _methane_materials()
    veil = material('Methane blast veil', (1.0, 0.48, 0.12), emission=2.6)
    veil.surface_render_method = 'BLENDED'
    veil.use_backface_culling = False
    veil.node_tree.nodes.get('Principled BSDF').inputs['Alpha'].default_value = 0.28

    wall = cone('Blast veil', (0.0, 0.0, 0.18), 0.88, 0.36, veil, top=0.98)
    bm = bmesh.new()
    bm.from_mesh(wall.data)
    caps = [face for face in bm.faces if len(face.verts) != 4]
    bmesh.ops.delete(bm, geom=caps, context='FACES_ONLY')
    bm.to_mesh(wall.data)
    bm.free()
    wall.data.update()

    bpy.ops.mesh.primitive_torus_add(
        major_segments=24,
        minor_segments=5,
        major_radius=0.96,
        minor_radius=0.032,
        location=(0.0, 0.0, 0.05),
    )
    ring = bpy.context.object
    ring.name = 'Blast shock ring'
    ring.data.materials.append(spark)

    # Central glowing core dome and outward concussive flame tongues.
    ico('Blast core', (0.0, 0.0, 0.14), (0.36, 0.36, 0.24), spark, subdivisions=1)
    flare_mats = (glow, spark, glow)
    count = 16
    for index in range(count):
        angle = index * math.tau / count
        radial = Vector((math.cos(angle), math.sin(angle), 0.0))
        tall = index % 2 == 0
        aimed_sliver(
            'Blast flare',
            radial * (0.58 if tall else 0.74) + Vector((0.0, 0.0, 0.04)),
            radial * 0.75 + Vector((0.0, 0.0, 0.65 if tall else 0.35)),
            (0.085, 0.42 if tall else 0.28, 0.085),
            flare_mats,
        )
    save_export('methane_bomb_burst')


def build_frost_bomb_burst():
    """Unit-radius icy cryo burst ring and radial frost spikes, scaled in game."""
    rime = rime_materials()
    veil = material('Frost bomb veil', (0.45, 0.80, 1.0), emission=2.0)
    veil.surface_render_method = 'BLENDED'
    veil.use_backface_culling = False
    veil.node_tree.nodes.get('Principled BSDF').inputs['Alpha'].default_value = 0.24

    wall = cone('Frost burst veil', (0.0, 0.0, 0.14), 0.86, 0.28, veil, top=0.96)
    bm = bmesh.new()
    bm.from_mesh(wall.data)
    caps = [face for face in bm.faces if len(face.verts) != 4]
    bmesh.ops.delete(bm, geom=caps, context='FACES_ONLY')
    bm.to_mesh(wall.data)
    bm.free()
    wall.data.update()

    bpy.ops.mesh.primitive_torus_add(
        major_segments=24,
        minor_segments=4,
        major_radius=0.97,
        minor_radius=0.022,
        location=(0.0, 0.0, 0.04),
    )
    ring = bpy.context.object
    ring.name = 'Frost burst ring'
    ring.data.materials.append(rime[1])

    ico('Frost burst core', (0.0, 0.0, 0.12), (0.30, 0.30, 0.20), rime[1], subdivisions=1)
    count = 18
    for index in range(count):
        angle = index * math.tau / count + (0.06 if index % 3 else -0.04)
        radial = Vector((math.cos(angle), math.sin(angle), 0.0))
        tall = index % 2 == 0
        aimed_sliver(
            'Frost burst shard',
            radial * (0.62 if tall else 0.78) + Vector((0.0, 0.0, 0.03)),
            radial * 0.60 + Vector((0.0, 0.0, 0.80 if tall else 0.45)),
            (0.065, 0.34 if tall else 0.22, 0.065),
            rime,
        )
    save_export('frost_bomb_burst')


def build_all(reset_fn):
    for builder in (
        build_methane_bomb,
        build_frost_bomb,
        build_methane_bomb_burst,
        build_frost_bomb_burst,
    ):
        reset_fn()
        builder()
