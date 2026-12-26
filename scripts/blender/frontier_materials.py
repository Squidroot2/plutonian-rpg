"""Build frontier crafting material pickups and renewing outcrop models."""

import math
import random

import bmesh
import bpy
from asset_helpers import box, cone, ico, material, save_export
from mathutils import Euler, Vector

NAMES = (
    'tholin_resin',
    'tholin_vent_outcrop',
    'frost_crystal',
    'frost_crystal_seam',
    'basalt_cord',
)


def _center_on_ground():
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


def _link_mesh(name, bm, mat, location=(0.0, 0.0, 0.0), rotation=(0.0, 0.0, 0.0)):
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = False
    mesh.update()
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    obj.location = location
    obj.rotation_euler = rotation
    bpy.context.collection.objects.link(obj)
    return obj


def _jitter_ico(name, pos, scale, mat, rng, strength=0.14, subdivisions=2):
    obj = ico(name, pos, scale, mat, subdivisions)
    for vert in obj.data.vertices:
        factor = 1.0 + rng.uniform(-strength, strength)
        vert.co.x *= factor
        vert.co.y *= factor
        vert.co.z *= 1.0 + rng.uniform(-strength * 0.7, strength * 0.7)
    for poly in obj.data.polygons:
        poly.use_smooth = False
    obj.data.update()
    return obj


def _crystal_spire(
    name,
    base_pos,
    radius,
    shaft_height,
    tip_height,
    mat,
    rotation=(0.0, 0.0, 0.0),
    top_scale=0.82,
    sides=6,
    twist=0.0,
):
    """Build a crisp flat-faceted hexagonal crystal prism capped by a pointed termination."""
    bm = bmesh.new()
    base_ring = []
    shoulder_ring = []
    for i in range(sides):
        angle = math.tau * i / sides
        base_ring.append(bm.verts.new((math.cos(angle) * radius, math.sin(angle) * radius, 0.0)))
        top_angle = angle + twist
        shoulder_ring.append(
            bm.verts.new(
                (
                    math.cos(top_angle) * radius * top_scale,
                    math.sin(top_angle) * radius * top_scale,
                    shaft_height,
                )
            )
        )
    apex = bm.verts.new((0.0, 0.0, shaft_height + tip_height))
    bm.faces.new(list(reversed(base_ring)))
    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((base_ring[i], base_ring[nxt], shoulder_ring[nxt], shoulder_ring[i]))
        bm.faces.new((shoulder_ring[i], shoulder_ring[nxt], apex))
    return _link_mesh(name, bm, mat, location=base_pos, rotation=rotation)


def _swept_tube(name, points, radius, mat, sides=6, closed=False, twist_turns=0.0):
    """Sweep a flat-faceted polygon along a 3D polyline."""
    count = len(points)
    bm = bmesh.new()
    rings = []
    for i, point in enumerate(points):
        prev_pt = points[(i - 1) % count] if closed or i > 0 else point
        next_pt = points[(i + 1) % count] if closed or i < count - 1 else point
        tangent = next_pt - prev_pt
        if tangent.length < 1e-6:
            tangent = Vector((1.0, 0.0, 0.0))
        tangent.normalize()
        up_ref = Vector((0.0, 0.0, 1.0)) if abs(tangent.z) < 0.92 else Vector((1.0, 0.0, 0.0))
        side_a = tangent.cross(up_ref).normalized()
        side_b = tangent.cross(side_a).normalized()
        t = i / count if closed else i / max(1, count - 1)
        twist = t * twist_turns * math.tau
        ring = []
        for s in range(sides):
            angle = math.tau * s / sides + twist
            offset = (side_a * math.cos(angle) + side_b * math.sin(angle)) * radius
            ring.append(bm.verts.new(point + offset))
        rings.append(ring)
    seg_count = count if closed else count - 1
    for i in range(seg_count):
        a = rings[i]
        b = rings[(i + 1) % count]
        for s in range(sides):
            nxt = (s + 1) % sides
            bm.faces.new((a[s], a[nxt], b[nxt], b[s]))
    if not closed:
        bm.faces.new(list(reversed(rings[0])))
        bm.faces.new(rings[-1])
    return _link_mesh(name, bm, mat)


def _braided_ring(name, center, rx, ry, tube_radius, mat, segments=20, phase=0.0):
    """Build a single undulating faceted strand following an elliptical coil."""
    points = []
    for i in range(segments):
        angle = math.tau * i / segments
        braid = math.sin(angle * 6.0 + phase)
        radial_shift = 1.0 + braid * 0.065
        z_shift = math.cos(angle * 6.0 + phase) * tube_radius * 0.55
        points.append(
            Vector(
                (
                    center[0] + math.cos(angle) * rx * radial_shift,
                    center[1] + math.sin(angle) * ry * radial_shift,
                    center[2] + z_shift,
                )
            )
        )
    return _swept_tube(name, points, tube_radius, mat, sides=6, closed=True, twist_turns=2.0)


def _binding_wrap(name, center, rotation, major_x, major_z, width, thickness, mat):
    """Build a flat-faceted strap wrapping around one side of the coiled cord."""
    bm = bmesh.new()
    sides = 8
    front = []
    back = []
    for i in range(sides):
        angle = math.tau * i / sides
        x = math.cos(angle) * major_x
        z = math.sin(angle) * major_z
        front.append(bm.verts.new((x, -width * 0.5, z)))
        back.append(bm.verts.new((x, width * 0.5, z)))
    inner_front = []
    inner_back = []
    for i in range(sides):
        angle = math.tau * i / sides
        x = math.cos(angle) * max(0.01, major_x - thickness)
        z = math.sin(angle) * max(0.01, major_z - thickness)
        inner_front.append(bm.verts.new((x, -width * 0.5, z)))
        inner_back.append(bm.verts.new((x, width * 0.5, z)))
    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((front[i], front[nxt], back[nxt], back[i]))
        bm.faces.new((inner_back[i], inner_back[nxt], inner_front[nxt], inner_front[i]))
        bm.faces.new((front[nxt], front[i], inner_front[i], inner_front[nxt]))
        bm.faces.new((back[i], back[nxt], inner_back[nxt], inner_back[i]))
    return _link_mesh(name, bm, mat, location=center, rotation=rotation)


def build_tholin_resin():
    """Build the dark amber-red tholin resin chunk pickup."""
    rng = random.Random(11351)
    host = material('Fractured ice host', (0.22, 0.31, 0.36), metal=0.1, roughness=0.42)
    crust = material('Tholin crust', (0.14, 0.055, 0.045), roughness=0.78)
    resin = material('Tholin resin', (0.48, 0.11, 0.045), emission=0.35, metal=0.05, roughness=0.26)
    ember = material('Tholin ember', (0.82, 0.24, 0.07), emission=1.45, roughness=0.20)

    _jitter_ico('Ice host base', (0.0, 0.0, 0.045), (0.18, 0.16, 0.048), host, rng, strength=0.16)
    _jitter_ico(
        'Ice host chip', (-0.09, 0.08, 0.068), (0.08, 0.07, 0.045), host, rng, strength=0.18
    )

    # Cooled pitch collar framing the glossy amber-red domes.
    _jitter_ico('Cooled pitch base', (0.01, -0.01, 0.082), (0.145, 0.13, 0.058), crust, rng, 0.14)
    _jitter_ico('Primary pitch lobe', (-0.02, -0.02, 0.135), (0.11, 0.095, 0.075), resin, rng, 0.12)
    _jitter_ico('Side pitch lobe', (0.09, 0.03, 0.105), (0.072, 0.068, 0.052), resin, rng, 0.15)
    _jitter_ico('Rear pitch lobe', (0.02, 0.085, 0.112), (0.068, 0.062, 0.056), crust, rng, 0.15)

    # Small warm thawed veins peeking between cooled lobes for dim-light readability.
    for idx, (pos, scale) in enumerate(
        (
            ((-0.035, -0.082, 0.118), (0.038, 0.026, 0.024)),
            ((0.048, -0.048, 0.148), (0.032, 0.024, 0.020)),
            ((0.055, 0.065, 0.118), (0.028, 0.022, 0.018)),
        )
    ):
        _jitter_ico(f'Thawed resin bead {idx}', pos, scale, ember, rng, strength=0.12)

    _center_on_ground()
    save_export('tholin_resin')


def build_tholin_vent_outcrop():
    """Build the renewing thawed pitch vent outcrop."""
    rng = random.Random(11352)
    basalt = material('Vent basalt', (0.17, 0.19, 0.22), roughness=0.82)
    frost = material('Thawed rim ice', (0.28, 0.40, 0.46), roughness=0.48)
    crust = material('Tholin crust', (0.28, 0.065, 0.035), roughness=0.42)
    pitch = material('Tholin pitch', (0.58, 0.12, 0.035), emission=0.65, roughness=0.22)
    heart = material('Vent heart', (0.86, 0.18, 0.035), emission=1.25, roughness=0.18)

    # Broad scoured base disk tying the vent into ground ice.
    _jitter_ico('Vent ice apron', (0.0, 0.0, 0.065), (0.48, 0.45, 0.085), frost, rng, 0.08)

    # Ring of 7 angled fractured basalt wedges forming an irregular vent collar.
    plate_count = 7
    for i in range(plate_count):
        angle = math.tau * i / plate_count + rng.uniform(-0.08, 0.08)
        radius = rng.uniform(0.28, 0.34)
        tilt = rng.uniform(0.32, 0.48)
        height = rng.uniform(0.28, 0.38)
        pos = (math.cos(angle) * radius, math.sin(angle) * radius, height * 0.44)
        wedge_plate = cone(
            f'Vent rim wedge {i}',
            pos,
            radius=0.155,
            depth=height,
            mat=basalt,
            top=0.075,
        )
        wedge_plate.scale = (1.15, 0.68, 1.0)
        wedge_plate.rotation_euler = Euler((tilt, 0.0, angle + math.pi * 0.5), 'XYZ')
        if i % 2 == 0:
            wedge = _jitter_ico(
                f'Rim frost wedge {i}',
                (math.cos(angle + 0.25) * 0.37, math.sin(angle + 0.25) * 0.37, 0.095),
                (0.14, 0.11, 0.085),
                frost,
                rng,
                0.14,
            )
            wedge.rotation_euler.z = angle

    # Recessed glowing amber-red pitch caldera clearly legible from above.
    caldera = cone('Pitch caldera well', (0.0, 0.0, 0.16), 0.26, 0.14, crust, top=0.23)
    caldera.rotation_euler.z = 0.2
    _jitter_ico('Thawed pitch heart', (0.0, 0.0, 0.22), (0.20, 0.19, 0.055), heart, rng, 0.09)
    _jitter_ico('Inner pitch bubble', (-0.04, 0.03, 0.27), (0.085, 0.072, 0.042), pitch, rng, 0.10)

    # Overflowing resin lobes spilling through gaps between the fractured rim plates.
    for i in range(5):
        angle = math.tau * i / 5.0 + 0.35
        lobe_mid = (math.cos(angle) * 0.24, math.sin(angle) * 0.24, 0.21)
        lobe = _jitter_ico(
            f'Overflow pitch lobe {i}', lobe_mid, (0.125, 0.082, 0.068), pitch, rng, 0.12
        )
        lobe.rotation_euler = (0.0, 0.42, angle)
        drip_pos = (math.cos(angle) * 0.36, math.sin(angle) * 0.36, 0.105)
        drip = _jitter_ico(
            f'Cooled pitch drip {i}', drip_pos, (0.095, 0.072, 0.052), crust, rng, 0.14
        )
        drip.rotation_euler.z = angle

    _center_on_ground()
    save_export('tholin_vent_outcrop')


def build_frost_crystal():
    """Build the crystalline frost crystal pickup chunk."""
    rng = random.Random(11353)
    host = material('Host slate', (0.09, 0.11, 0.14), roughness=0.82)
    body = material(
        'Frost crystal body', (0.34, 0.72, 0.84), emission=0.55, metal=0.12, roughness=0.22
    )
    core = material('Frost crystal core', (0.58, 0.92, 1.0), emission=1.85, roughness=0.15)

    _jitter_ico('Host rock base', (0.0, 0.0, 0.048), (0.155, 0.14, 0.052), host, rng, 0.18)

    # Central hero hexagonal spire flanked by angled secondary prisms.
    _crystal_spire(
        'Main frost spire',
        (0.0, 0.0, 0.04),
        radius=0.058,
        shaft_height=0.20,
        tip_height=0.095,
        mat=body,
        rotation=(0.08, -0.06, 0.25),
        twist=0.06,
    )
    for idx, (offset, radius, shaft, tip, rot) in enumerate(
        (
            ((0.065, -0.025, 0.035), 0.038, 0.13, 0.065, (0.28, 0.44, 0.6)),
            ((-0.072, -0.015, 0.038), 0.036, 0.115, 0.058, (-0.18, -0.52, -0.4)),
            ((0.018, 0.068, 0.034), 0.034, 0.105, 0.052, (-0.48, 0.16, 1.1)),
            ((-0.042, 0.058, 0.032), 0.028, 0.085, 0.045, (-0.42, -0.35, 0.2)),
            ((0.025, -0.078, 0.032), 0.026, 0.075, 0.042, (0.56, 0.12, -0.3)),
        )
    ):
        _crystal_spire(f'Secondary spire {idx}', offset, radius, shaft, tip, body, rotation=rot)

    # Concentrated icy-cyan inner shards at the cluster heart for dim-light visibility.
    _crystal_spire(
        'Core frost shard A',
        (0.016, -0.022, 0.05),
        radius=0.028,
        shaft_height=0.12,
        tip_height=0.06,
        mat=core,
        rotation=(0.24, 0.14, 0.8),
    )
    _crystal_spire(
        'Core frost shard B',
        (-0.026, 0.018, 0.05),
        radius=0.024,
        shaft_height=0.095,
        tip_height=0.05,
        mat=core,
        rotation=(-0.20, -0.24, -0.5),
    )

    _center_on_ground()
    save_export('frost_crystal')


def build_frost_crystal_seam():
    """Build the renewing crystalline frost seam outcrop."""
    rng = random.Random(11354)
    basalt = material('Seam basalt', (0.16, 0.19, 0.23), roughness=0.82)
    frost = material('Seam frost', (0.30, 0.43, 0.49), roughness=0.50)
    body = material(
        'Frost crystal body', (0.34, 0.72, 0.84), emission=0.65, metal=0.12, roughness=0.22
    )
    core = material('Frost crystal core', (0.58, 0.92, 1.0), emission=2.1, roughness=0.15)

    # Split ridge of dark basalt framing a luminous central fissure.
    for side in (-1, 1):
        ridge = _jitter_ico(
            f'Seam ridge {side}',
            (0.0, side * 0.20, 0.10),
            (0.49, 0.155, 0.125),
            basalt,
            rng,
            strength=0.12,
        )
        ridge.rotation_euler = (side * -0.14, 0.0, side * 0.05)
        shoulder = _jitter_ico(
            f'Seam frost shoulder {side}',
            (side * 0.14, side * 0.27, 0.070),
            (0.32, 0.12, 0.078),
            frost,
            rng,
            strength=0.12,
        )
        shoulder.rotation_euler.z = side * -0.12

    # Two opposed tall hero spires plus medium prisms and low crystal teeth.
    spires = (
        ((-0.11, -0.02, 0.07), 0.10, 0.37, 0.17, (0.14, -0.24, 0.25), body),
        ((0.14, 0.03, 0.07), 0.092, 0.34, 0.16, (-0.18, 0.28, -0.45), body),
        ((-0.29, 0.05, 0.06), 0.070, 0.25, 0.13, (-0.22, -0.48, 0.6), body),
        ((0.30, -0.04, 0.06), 0.066, 0.23, 0.12, (0.26, 0.46, -0.2), body),
        ((0.02, -0.06, 0.07), 0.062, 0.22, 0.12, (0.34, 0.08, 0.9), body),
        ((-0.03, 0.06, 0.07), 0.058, 0.20, 0.11, (-0.36, -0.06, -0.7), body),
        ((-0.38, -0.04, 0.05), 0.048, 0.14, 0.08, (0.28, -0.58, 0.2), body),
        ((0.40, 0.04, 0.05), 0.046, 0.13, 0.08, (-0.26, 0.60, -0.3), body),
        ((0.20, -0.07, 0.07), 0.044, 0.13, 0.08, (0.42, 0.30, 0.1), body),
        ((-0.20, 0.07, 0.07), 0.042, 0.12, 0.08, (-0.44, -0.26, 0.4), body),
    )
    for idx, (pos, radius, shaft, tip, rot, mat) in enumerate(spires):
        _crystal_spire(f'Seam spire {idx}', pos, radius, shaft, tip, mat, rotation=rot, twist=0.05)

    # Luminous core wedges anchored directly along the fissure throat.
    for idx, (pos, radius, shaft, tip, rot) in enumerate(
        (
            ((0.0, 0.0, 0.06), 0.062, 0.24, 0.13, (0.08, 0.05, 0.4)),
            ((-0.18, 0.0, 0.06), 0.045, 0.16, 0.09, (-0.12, -0.22, 0.2)),
            ((0.21, -0.01, 0.06), 0.044, 0.15, 0.08, (0.14, 0.20, -0.3)),
        )
    ):
        _crystal_spire(f'Fissure core shard {idx}', pos, radius, shaft, tip, core, rotation=rot)

    _center_on_ground()
    save_export('frost_crystal_seam')


def build_basalt_cord():
    """Build the coiled woven basalt fibre cord pickup."""
    dark_fibre = material('Woven basalt fibre', (0.19, 0.20, 0.24), roughness=0.84)
    light_fibre = material('Braided basalt strand', (0.34, 0.36, 0.41), roughness=0.74)
    binding = material('Frontier binding', (0.58, 0.33, 0.12), emission=0.25, roughness=0.58)
    clasp = material('Salvaged clasp', (0.42, 0.49, 0.54), metal=0.75, roughness=0.36)

    # Three stacked slightly staggered coiled rings with alternating braided strands.
    layers = (
        ((0.0, 0.0, 0.024), 0.158, 0.132, 0.0),
        ((0.008, -0.006, 0.060), 0.150, 0.126, 0.65),
        ((-0.006, 0.005, 0.096), 0.142, 0.120, 1.25),
    )
    for idx, (center, rx, ry, phase) in enumerate(layers):
        _braided_ring(f'Cord coil dark {idx}', center, rx, ry, 0.021, dark_fibre, phase=phase)
        _braided_ring(
            f'Cord coil light {idx}',
            (center[0], center[1], center[2] + 0.004),
            rx - 0.008,
            ry - 0.008,
            0.015,
            light_fibre,
            phase=phase + math.pi,
        )

    # Opposing ochre-amber frontier binding wraps and brushed alloy clasps.
    for side in (-1, 1):
        wrap_x = side * 0.146
        _binding_wrap(
            f'Binding wrap {side}',
            (wrap_x, 0.0, 0.060),
            (0.0, 0.0, 0.0),
            major_x=0.044,
            major_z=0.062,
            width=0.036,
            thickness=0.014,
            mat=binding,
        )
        fastener = box(
            f'Binding clasp {side}',
            (wrap_x + side * 0.044, 0.0, 0.062),
            (0.014, 0.044, 0.034),
            clasp,
        )
        fastener.rotation_euler.y = side * 0.08

    # Short tied tail curving clear of the coil with a crimped alloy ferrule.
    tail_points = [
        Vector((0.055, -0.118, 0.095)),
        Vector((0.105, -0.155, 0.072)),
        Vector((0.155, -0.165, 0.038)),
        Vector((0.188, -0.142, 0.024)),
    ]
    _swept_tube('Cord tail', tail_points, 0.019, dark_fibre, sides=6, closed=False, twist_turns=1.0)
    tail_dir = (tail_points[-1] - tail_points[-2]).normalized()
    ferrule = cone(
        'Cord ferrule',
        tail_points[-1] + tail_dir * 0.012,
        0.022,
        0.036,
        clasp,
        top=0.018,
    )
    ferrule.rotation_euler = tail_dir.to_track_quat('Z', 'Y').to_euler()

    _center_on_ground()
    save_export('basalt_cord')


def build_all(reset):
    """Build and export every frontier material pickup and outcrop."""
    for builder in (
        build_tholin_resin,
        build_tholin_vent_outcrop,
        build_frost_crystal,
        build_frost_crystal_seam,
        build_basalt_cord,
    ):
        reset()
        builder()
