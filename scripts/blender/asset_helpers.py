"""Shared Blender primitives and GLB export helpers."""

from pathlib import Path

import bpy
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[2]


def material(name, color, emission=0, metal=0, *, roughness=0.65):
    m = bpy.data.materials.new(name)
    m.diffuse_color = (*color, 1)
    m.use_nodes = True
    p = m.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value = (*color, 1)
    p.inputs['Roughness'].default_value = roughness
    p.inputs['Metallic'].default_value = metal
    p.inputs['Emission Color'].default_value = (*color, 1)
    p.inputs['Emission Strength'].default_value = emission
    return m


def finish(name, mat, scale):
    o = bpy.context.object
    o.name = name
    o.scale = scale
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if mat:
        o.data.materials.append(mat)
    return o


def ico(name, pos, scale, mat, subdivisions=1):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=subdivisions, radius=1, location=pos)
    return finish(name, mat, scale)


def box(name, pos, scale, mat):
    bpy.ops.mesh.primitive_cube_add(size=1, location=pos)
    return finish(name, mat, scale)


def cone(name, pos, radius, depth, mat, top=0):
    bpy.ops.mesh.primitive_cone_add(
        vertices=8, radius1=radius, radius2=top, depth=depth, location=pos
    )
    return finish(name, mat, (1, 1, 1))


def center_on_ground():
    """Apply transforms, center every mesh horizontally around the origin, and rest on z = 0."""
    bpy.context.view_layer.update()
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == 'MESH']
    if not meshes:
        raise ValueError('Cannot ground an empty scene')
    # Bake rotation and scale so glTF local AABBs match the world bounds checked by plutonian-assets.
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


def save_export(name):
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
    export(name)


def join_skin():
    """Batch rigid plates under one skin, preserving bone weights and material slots.

    Only run on the export scene after saving the editable, separate parts.
    """
    # The worm's jaws and inner glow must remain separately addressable during
    # windup and death. Both use the same per-worm Warm throat material.
    parts = [
        obj
        for obj in bpy.context.scene.objects
        if obj.type == 'MESH' and obj.find_armature() and 'Warm throat' not in obj.data.materials
    ]
    if len(parts) < 2:
        return
    if any(obj.find_armature() != parts[0].find_armature() for obj in parts):
        raise ValueError('Cannot combine parts from different armatures')
    bpy.context.view_layer.update()
    with bpy.context.temp_override(active_object=parts[0], selected_editable_objects=parts):
        bpy.ops.object.join()


def export(name):
    if name in ('plutonian', 'ice_worm'):
        join_skin()
    bpy.ops.export_scene.gltf(
        filepath=str(ROOT / 'assets/models' / f'{name}.glb'),
        export_format='GLB',
        export_animations=True,
        export_animation_mode='ACTIONS',
        export_force_sampling=True,
        export_yup=True,
        # Builds are chosen per actor at runtime; a sampled weight track would
        # overwrite that choice every time a clip plays.
        export_morph_animation=False,
        export_lights=False,
        export_cameras=False,
    )
