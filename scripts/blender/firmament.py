"""Bake the Surface sky, Charon and wind-scoured ice into the outpost GLB."""

import math

import bpy
import numpy as np
from asset_helpers import material


def noise(rng, u, v, columns, rows):
    """Smooth periodic lattice noise. Wrapping both axes also supports tiled ice."""

    def axis(coordinate, count):
        scaled = coordinate * count
        cell = np.floor(scaled).astype(np.int32)
        t = scaled - cell
        return cell % count, (cell + 1) % count, t * t * (3 - 2 * t)

    grid = rng.uniform(-1, 1, (rows, columns)).astype(np.float32)
    x, xx, a = axis(u, columns)
    y, yy, b = axis(v, rows)
    return (1 - b) * ((1 - a) * grid[y, x] + a * grid[y, xx]) + b * (
        (1 - a) * grid[yy, x] + a * grid[yy, xx]
    )


def clouds(rng, u, v, columns, rows, octaves=6):
    return sum(noise(rng, u, v, columns << i, rows << i) * 0.57**i for i in range(octaves))


def packed_image(name, rgb):
    height, width, _ = rgb.shape
    image = bpy.data.images.new(name, width, height, alpha=False)
    rgba = np.ones((height, width, 4), dtype=np.float32)
    rgba[:, :, :3] = np.clip(rgb / 255, 0, 1)
    image.pixels.foreach_set(rgba.ravel())
    image.pack()
    return image


def texture(mat, rgb):
    tree = mat.node_tree
    node = tree.nodes.new('ShaderNodeTexImage')
    node.image = packed_image(mat.name, rgb)
    node.location = (-540, 300)
    tree.links.new(node.outputs['Color'], tree.nodes['Principled BSDF'].inputs['Base Color'])


def coordinates(width, height):
    return (
        (np.arange(width, dtype=np.float32) + 0.5) / width,
        (np.arange(height, dtype=np.float32)[:, None] + 0.5) / height,
    )


def sky_map():
    """One seamless panorama from -12 to 60 degrees, with a faint ice horizon."""
    rng = np.random.default_rng(917)
    width, height = 6144, 1229
    u, v = coordinates(width, height)
    az = math.tau * u
    altitude = v * 72 - 12
    turbulence = clouds(rng, u, v, 22, 5, 8)
    warp = clouds(rng, u + 0.013 * turbulence, v, 10, 3)
    # A tilted stream of dust, with a dark branching rift down its spine.
    latitude = altitude - 16 - 15 * np.sin(2 * az - 0.7) - 4 * warp
    plume = (
        np.exp(-((latitude / 8) ** 2)) * np.maximum(0, 0.74 + 0.38 * turbulence + 0.38 * warp) ** 2
    )
    plume *= 1 - 0.86 * np.exp(-(((latitude - 2 * turbulence) / 1.85) ** 2))
    dusk = np.exp(-(((altitude - 3) / 12) ** 2))
    rgb = np.zeros((height, width, 3), dtype=np.float32)
    rgb[:] = (2, 2, 6)
    rgb += dusk[:, :, None] * (16, 12, 22)
    rgb += plume[:, :, None] * (28, 19, 34)
    rgb += (np.maximum(0, warp) * plume)[:, :, None] * (15, 8, 3)
    # Folded curtains with an ice-green lower edge and a fading violet crown.
    # assets/shaders/aurora_shimmer.wesl repeats this shape; change both together.
    fold = az + 0.08 * np.sin(7 * az) + 0.03 * np.sin(17 * az + v * 2) + v * 0.16
    edge = 13 + 6 * np.sin(3 * fold) + 3 * np.sin(6 * fold + 0.8) + 1.2 * np.sin(14 * fold)
    rays = clouds(rng, fold / math.tau, v, 160, 2, 5)
    strength = (0.56 + 0.44 * np.cos(az * 2 + 0.4)) * np.maximum(0, 0.85 + 0.32 * rays)
    for offset, gain in [(0, 1), (3, 0.32)]:
        h = altitude - edge - offset
        veil = strength * gain * np.exp(-np.maximum(h, 0) / 4 - np.maximum(-h, 0) ** 2 / 1.8)
        rgb += veil[:, :, None] * (12, 55, 46)
        rgb += (veil * np.maximum(0, h) / 8)[:, :, None] * (36, 0, 58)
    # Stars retain their full contrast even when the diffuse sky is faint.
    for _ in range(12500):
        y = rng.integers(210, height - 9)
        x = rng.integers(width)
        power = rng.random() ** 5
        radius = 1 if power < 0.95 else 7
        dy, dx = np.mgrid[-radius : radius + 1, -radius : radius + 1]
        r2 = dx * dx + dy * dy
        star = (42 + 240 * power) * np.exp(-r2 / (0.62 + power * 0.7))
        if radius > 1:
            star += 44 * np.exp(-r2 / 13) + 70 * np.exp(-np.abs(dx * dy) * 3 - r2 / 18)
        tint = (1, 0.82, 0.64) if rng.random() < 0.19 else (0.79, 0.91, 1)
        rgb[y + dy, (x + dx) % width] += star[:, :, None] * tint
    return rgb


def sky():
    # Latitude rings stop above the highest playable camera angle.
    segments = 192
    rings = 36
    vertices, faces = [], []
    for j in range(rings + 1):
        latitude = math.radians(-12 + 72 * j / rings)
        radius = 700 * math.cos(latitude)
        for i in range(segments + 1):
            angle = math.tau * i / segments
            vertices.append(
                (radius * math.sin(angle), radius * math.cos(angle), 700 * math.sin(latitude))
            )
            if i and j:
                k = len(vertices) - 1
                faces.append((k - segments - 2, k - segments - 1, k, k - 1))
    mesh = bpy.data.meshes.new('Polar night')
    mesh.from_pydata(vertices, [], faces)
    uv = mesh.uv_layers.new()
    for loop in mesh.loops:
        j, i = divmod(loop.vertex_index, segments + 1)
        uv.data[loop.index].uv = (i / segments, j / rings)
    obj = bpy.data.objects.new('Polar night', mesh)
    bpy.context.collection.objects.link(obj)
    mat = material('Polar night', (1, 1, 1))
    texture(mat, sky_map())
    mesh.materials.append(mat)


def charon():
    rng = np.random.default_rng(781)
    u, v = coordinates(1024, 512)
    relief = clouds(rng, u, v, 15, 7)
    albedo = 150 + 37 * relief + 30 * clouds(rng, u, v, 4, 2)
    for _ in range(320):
        cx, cy = rng.uniform(0.06, 0.94, 2)
        radius = rng.uniform(0.004, 0.047) ** 2 / 0.047
        x = (u - cx) * 2 * math.sin(math.pi * cy) / radius
        y = (v - cy) / radius
        d = np.sqrt(x * x + y * y)
        albedo += (22 - 55 * y) * np.exp(-(((d - 0.86) / 0.19) ** 2)) - 30 * np.exp(-d * d)
    cap = np.clip((v - 0.7 + relief * 0.045) * 12, 0, 1)
    rgb = albedo[:, :, None] * (1, 0.97, 0.91) - cap[:, :, None] * (40, 81, 85)
    mat = material('Charon rock', (1, 1, 1))
    texture(mat, rgb)
    bpy.ops.mesh.primitive_uv_sphere_add(
        segments=96, ring_count=64, radius=18, location=(-72, 100, 65)
    )
    moon = bpy.context.object
    moon.name = 'Charon'
    moon.data.materials.append(mat)
    for face in moon.data.polygons:
        face.use_smooth = True


def ice_sheet(*names):
    rng = np.random.default_rng(193)
    u, v = coordinates(1024, 1024)
    warp = clouds(rng, u, v, 4, 6)
    drift = clouds(rng, u, v + warp * 0.06, 5, 28)
    grain = clouds(rng, u, v, 32, 32)
    veins = abs(clouds(rng, u + 0.012 * grain, v + 0.01 * warp, 6, 6, 4))
    seams = np.exp(-veins * 65) - 0.5 * np.exp(-veins * 11)
    frost = np.maximum(0, drift + 0.5 * warp + 0.22 * grain)
    value = 9 * warp + 7 * grain + 17 * frost + 45 * seams
    mat = material('Scoured ice', (1, 1, 1), metal=0.19, roughness=0.38)
    texture(mat, (94, 106, 112) + value[:, :, None] * (1, 1, 1))
    for name in names:
        mesh = bpy.data.objects[name].data
        mesh.materials[0] = mat
        uv = mesh.uv_layers.active or mesh.uv_layers.new()
        for loop in mesh.loops:
            uv.data[loop.index].uv = mesh.vertices[loop.vertex_index].co.xy / 17


def listening_flats():
    ice_sheet('Flats solid Floor', 'Flats solid Charon overlook')
    # Wrap the beds of dark mineral around the rim at a consistent elevation.
    rng = np.random.default_rng(276)
    u, v = coordinates(512, 512)
    warp = clouds(rng, u, v, 4, 4)
    layers = clouds(rng, u, v + 0.046 * warp, 5, 22)
    veins = np.exp(-32 * abs(layers + 0.55))
    mineral = 13 * layers + 11 * warp + 30 * veins + 6 * clouds(rng, u, v, 19, 25)
    mesh = bpy.data.objects['Perimeter solid Listening Flats cliffs'].data
    # Keep the three authored face groups in their collision-export order.
    for index, (name, tint) in enumerate(
        [
            ('Layered shale', (68, 64, 74)),
            ('Layered ice', (80, 92, 98)),
            ('Layered rime', (108, 115, 118)),
        ]
    ):
        rock = material(name, (1, 1, 1), metal=0.12)
        texture(rock, tint + mineral[:, :, None] * (0.86, 1, 0.91))
        mesh.materials[index] = rock
    uv = mesh.uv_layers.new()
    for face in mesh.polygons:
        for index in face.loop_indices:
            x, y, z = mesh.vertices[mesh.loops[index].vertex_index].co
            horizontal = x if abs(face.normal.y) > abs(face.normal.x) else y
            uv.data[index].uv = (horizontal / 23, z / 18)
