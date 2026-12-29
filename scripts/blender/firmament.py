"""Bake the Surface sky, Charon and wind-scoured ice into the outpost GLB."""

import math
from itertools import pairwise

import bmesh
import bpy
import numpy as np
import worm_nest
from asset_helpers import material
from mathutils import Vector
from mathutils.bvhtree import BVHTree

ICE = 'Scoured ice'
ICE_TINT = 'Ice tint'
# Color and relief repeat over the tile map. Gloss covers the region once.
TILE_UV = 'UVMap'
REGION_UV = 'Region'
ICE_TILE_M = 17
ICE_TEXELS = 1024
TINT_CELL_M = 2

RIDGE_HEIGHT_M = 0.02
FROST_HEIGHT_M = 0.008
FRACTURE_DEPTH_M = 0.01
MAX_ICE_SLOPE = 0.2
RELIEF_SOFTENING = 6

# Open ice turns to frost across this range of the shared rime field.
FROST_EDGE = (-0.1, 0.95)
EXPOSED_ROUGHNESS = 0.4
FRACTURE_ROUGHNESS = 0.62
FROST_ROUGHNESS = 0.88
ICE_METAL = 0.19

# Linear tints. Frost beside foundations keeps the full color.
OPEN_TINT = 0.74
WORN_TINT = 0.6
TRACK_TINT = (0.56, 0.95, 1)

# Boots and wheels clear the frost nearest the middle of a route.
WORN_M = 1.2
FADED_M = 3.8
# Frost collects this far from a wall, post or cliff.
SHELTER_M = 2.4
OUTLINE_HEIGHT_M = 0.2
WEATHER_M = 28

WAGON_TRACKS = (
    'Polished wagon track',
    'Track to the overlook',
    'Track to the crossing inn',
    'Track to the trapper pass',
)
OVERLOOK_CLIMB = [(-115, -100), (-118, -72)]
COURTYARD = (0, 2)
CAVERN_MOUTH = (0, 104)
COURTYARD_ROUTES = [
    [(-30, -24), (-20, -16), (-4, -10), (4, -6), COURTYARD],
    [(6, 3), COURTYARD, (-5, 14), (-8, 16.5), (-24, 16.5)],
]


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


def packed_image(name, rgb, *, data=False):
    """Pack 0-255 texels. Data maps skip the sRGB transfer that color uses."""
    height, width, _ = rgb.shape
    image = bpy.data.images.new(name, width, height, alpha=False, is_data=data)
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


def ice_relief(u, v):
    """Evaluate the wind-scoured ice at tile coordinates, 0 to 1 along each axis.

    Colour, relief and gloss all come from these fields. The seed is local, so
    sampling a whole region returns the same ice as sampling one tile.
    """
    rng = np.random.default_rng(193)
    warp = clouds(rng, u, v, 4, 6)
    drift = clouds(rng, u, v + warp * 0.06, 5, 28)
    grain = clouds(rng, u, v, 32, 32)
    veins = abs(clouds(rng, u + 0.012 * grain, v + 0.01 * warp, 6, 6, 4))
    return warp, drift, grain, veins, drift + 0.5 * warp + 0.22 * grain


def smoothstep(low, high, value):
    t = np.clip((value - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def ice_color():
    warp, _, grain, veins, rime = ice_relief(*coordinates(ICE_TEXELS, ICE_TEXELS))
    seams = np.exp(-veins * 65) - 0.5 * np.exp(-veins * 11)
    value = 9 * warp + 7 * grain + 17 * np.maximum(0, rime) + 45 * seams
    srgb = ((94, 106, 112) + value[:, :, None] * (1, 1, 1)) / 255
    # Vertex tints only darken, so lift the shared color until open ice keeps its value.
    linear = ((srgb + 0.055) / 1.055) ** 2.4 / OPEN_TINT
    return 255 * (1.055 * linear ** (1 / 2.4) - 0.055)


def ice_normals():
    """Tangent-space relief for one tile, with slopes measured in metres."""
    u, v = coordinates(ICE_TEXELS, ICE_TEXELS)
    _, drift, grain, veins, rime = ice_relief(u, v)
    height = (
        RIDGE_HEIGHT_M * drift
        + FROST_HEIGHT_M * smoothstep(*FROST_EDGE, rime) * (1 + 0.35 * grain)
        - FRACTURE_DEPTH_M * np.exp(-veins * 38)
    )
    # Wind polish rounds the ripples, which would otherwise read as moving water.
    for _ in range(RELIEF_SOFTENING):
        for axis in (0, 1):
            height = (np.roll(height, -1, axis) + 2 * height + np.roll(height, 1, axis)) / 4
    texel = ICE_TILE_M / ICE_TEXELS
    slope_x = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) / (2 * texel)
    slope_y = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) / (2 * texel)
    # Compress the steepest texels so the frost grain cannot sparkle.
    steepness = np.sqrt(1 + (slope_x**2 + slope_y**2) / MAX_ICE_SLOPE**2)
    normal = np.stack([-slope_x / steepness, -slope_y / steepness, np.ones_like(height)], axis=-1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    return 255 * (0.5 + 0.5 * normal)


class IceRegion:
    """A plan-view raster over one stretch of ice, shared by its gloss map and vertex tint."""

    def __init__(self, floors, texels):
        corners = [
            (floor.matrix_world @ vertex.co).xy
            for floor in floors
            for vertex in floor.data.vertices
        ]
        self.low = np.min(corners, axis=0)
        self.size = np.max(corners, axis=0) - self.low
        u, v = coordinates(*texels)
        self.x = self.low[0] + self.size[0] * u
        self.y = self.low[1] + self.size[1] * v

    def uv(self, point):
        return (point.x - self.low[0]) / self.size[0], (point.y - self.low[1]) / self.size[1]

    def distance(self, segments, reach):
        """Distance in metres to the nearest plan-view segment, capped at reach."""
        field = np.full((self.y.size, self.x.size), reach, dtype=np.float32)
        for (ax, ay), (bx, by) in segments:
            columns = slice(*np.searchsorted(self.x, (min(ax, bx) - reach, max(ax, bx) + reach)))
            rows = slice(*np.searchsorted(self.y[:, 0], (min(ay, by) - reach, max(ay, by) + reach)))
            x, y = self.x[columns] - ax, self.y[rows] - ay
            dx, dy = bx - ax, by - ay
            t = np.clip((x * dx + y * dy) / max(dx * dx + dy * dy, 1e-9), 0, 1)
            near = field[rows, columns]
            np.minimum(near, np.hypot(x - t * dx, y - t * dy), out=near)
        return field

    def sample(self, field, point):
        u, v = self.uv(point)
        row = min(max(int(v * self.y.size), 0), self.y.size - 1)
        column = min(max(int(u * self.x.size), 0), self.x.size - 1)
        return float(field[row, column])


def walking_height(sheets, floor):
    """Return a height lookup over every sheet, extending the floor past its edges."""
    points, faces = [], []
    for sheet in sheets:
        start = len(points)
        points.extend(sheet.matrix_world @ vertex.co for vertex in sheet.data.vertices)
        faces.extend([start + i for i in face.vertices] for face in sheet.data.polygons)
    tree = BVHTree.FromPolygons(points, faces)
    # The floors are planes that only tilt along Y.
    origin = floor.matrix_world.translation
    top = origin.z + max(vertex.co.z for vertex in floor.data.vertices)
    slope = math.tan(floor.rotation_euler.x)

    def height(point):
        plane = top + slope * (point.y - origin.y)
        hit = tree.ray_cast(Vector((point.x, point.y, 1000)), Vector((0, 0, -1)))[0]
        return max(plane, hit.z) if hit else plane

    return height


def foundation_outlines(sheets, height):
    """Trace walls, posts and cliffs where they pass just above the walking surface."""
    outlines = []
    for obj in bpy.context.scene.objects:
        if obj.type != 'MESH' or obj in sheets:
            continue
        points = [obj.matrix_world @ vertex.co for vertex in obj.data.vertices]
        clearances = [point.z - height(point) - OUTLINE_HEIGHT_M for point in points]
        if not clearances or min(clearances) > 0 or max(clearances) < 0:
            continue
        obj.data.calc_loop_triangles()
        for triangle in obj.data.loop_triangles:
            crossings = []
            for i, j in pairwise((*triangle.vertices, triangle.vertices[0])):
                if (clearances[i] > 0) != (clearances[j] > 0):
                    t = clearances[i] / (clearances[i] - clearances[j])
                    crossings.append(tuple(points[i].lerp(points[j], t).xy))
            if crossings:
                outlines.append(crossings)
    return outlines


def ice_gloss(region, origin, rime_shift, wear):
    """Roughness and metalness for a whole region, aligned with the tiled relief."""
    texel = region.size / (region.x.size, region.y.size)
    roughness = np.zeros_like(rime_shift)
    metal = np.zeros_like(rime_shift)
    # Each texel spans several relief texels, so average a few samples of the finish.
    offsets = [(x, y) for x in (-0.25, 0.25) for y in (-0.25, 0.25)]
    for dx, dy in offsets:
        _, drift, _, veins, rime = ice_relief(
            (region.x + dx * texel[0] - origin.x) / ICE_TILE_M,
            (region.y + dy * texel[1] - origin.y) / ICE_TILE_M,
        )
        frost = smoothstep(*FROST_EDGE, rime + rime_shift)
        exposed = EXPOSED_ROUGHNESS + 0.07 * smoothstep(-0.2, 0.7, drift) - 0.05 * wear
        ice = exposed + (FRACTURE_ROUGHNESS - exposed) * np.exp(-veins * 38)
        roughness += (ice + (FROST_ROUGHNESS - ice) * frost) / len(offsets)
        metal += ICE_METAL * (1 - 0.85 * frost) / len(offsets)
    return 255 * np.stack([np.ones_like(roughness), roughness, metal], axis=-1)


def ice_material(gloss):
    """Replace the shared ice finish, with gloss laid once across the whole region."""
    for collection in (bpy.data.materials, bpy.data.images):
        for old in [item for item in collection if item.name.startswith(ICE)]:
            collection.remove(old)
    mat = material(ICE, (1, 1, 1))
    tree = mat.node_tree
    surface = tree.nodes['Principled BSDF']

    def image(name, rgb, uv_map, *, data=True):
        coordinate = tree.nodes.new('ShaderNodeUVMap')
        coordinate.uv_map = uv_map
        node = tree.nodes.new('ShaderNodeTexImage')
        node.image = packed_image(name, rgb, data=data)
        tree.links.new(coordinate.outputs['UV'], node.inputs['Vector'])
        return node.outputs['Color']

    tint = tree.nodes.new('ShaderNodeVertexColor')
    tint.layer_name = ICE_TINT
    mix = tree.nodes.new('ShaderNodeMix')
    mix.data_type = 'RGBA'
    mix.blend_type = 'MULTIPLY'
    sockets = {socket.identifier: socket for socket in (*mix.inputs, *mix.outputs)}
    sockets['Factor_Float'].default_value = 1
    tree.links.new(image(ICE, ice_color(), TILE_UV, data=False), sockets['A_Color'])
    tree.links.new(tint.outputs['Color'], sockets['B_Color'])
    tree.links.new(sockets['Result_Color'], surface.inputs['Base Color'])

    normal = tree.nodes.new('ShaderNodeNormalMap')
    normal.uv_map = TILE_UV
    tree.links.new(image(f'{ICE} normal', ice_normals(), TILE_UV), normal.inputs['Color'])
    tree.links.new(normal.outputs['Normal'], surface.inputs['Normal'])

    channels = tree.nodes.new('ShaderNodeSeparateColor')
    tree.links.new(image(f'{ICE} gloss', gloss, REGION_UV), channels.inputs['Color'])
    tree.links.new(channels.outputs['Green'], surface.inputs['Roughness'])
    tree.links.new(channels.outputs['Blue'], surface.inputs['Metallic'])
    return mat


def divide_floor(mesh):
    """Cut the walking surface into cells for its tint without moving it."""
    cells = bmesh.new()
    cells.from_mesh(mesh)
    for axis in range(2):
        normal = Vector((axis == 0, axis == 1, 0))
        ends = [vertex.co[axis] for vertex in cells.verts]
        first, last = min(ends) // TINT_CELL_M + 1, max(ends) // TINT_CELL_M
        for step in range(int(first), int(last) + 1):
            faces = [face for face in cells.faces if face.normal.z > 0.5]
            edges = {edge for face in faces for edge in face.edges}
            verts = {vertex for face in faces for vertex in face.verts}
            bmesh.ops.bisect_plane(
                cells,
                geom=[*verts, *edges, *faces],
                dist=0.001,
                plane_co=normal * step * TINT_CELL_M,
                plane_no=normal,
            )
    cells.to_mesh(mesh)
    cells.free()


def ice_sheet(floor_name, landform_names, track_names, *, routes, texels, extension_names=()):
    """Finish a floor, its walkable landforms and its tracks as one stretch of ice.

    Extensions carry the floor's own plane past its edge.
    Only the floors gain vertices. Landforms and tracks keep their authored topology,
    and tracks keep a colder color so travellers can still pick them out.
    """
    bpy.context.view_layer.update()
    floor = bpy.data.objects[floor_name]
    floors = [floor, *(bpy.data.objects[name] for name in extension_names)]
    landforms = [bpy.data.objects[name] for name in landform_names]
    tracks = [bpy.data.objects[name] for name in track_names]
    region = IceRegion(floors, texels)
    outlines = foundation_outlines(
        [*floors, *landforms, *tracks], walking_height([*floors, *landforms], floor)
    )
    shelter = 1 - smoothstep(0, SHELTER_M, region.distance(outlines, SHELTER_M))
    segments = [segment for route in routes for segment in pairwise(route)]
    wear = 1 - smoothstep(WORN_M, FADED_M, region.distance(segments, FADED_M))
    wear *= 1 - shelter
    # Broad drifts outlast the tile, so its pattern never reads as a grid.
    columns, rows = np.maximum(2, region.size / WEATHER_M).astype(int)
    weather = clouds(np.random.default_rng(876), *coordinates(*texels), columns, rows, 3)
    rime_shift = 0.6 * weather + 1.1 * shelter - 0.9 * wear
    origin = floor.matrix_world.translation
    mat = ice_material(ice_gloss(region, origin, rime_shift, wear))
    tint = OPEN_TINT * (1 + 0.12 * np.clip(weather, -1, 1))
    tint += (1 - tint) * shelter - (tint - WORN_TINT) * wear
    for sheet in floors:
        divide_floor(sheet.data)
    for obj in (*floors, *landforms, *tracks):
        mesh = obj.data
        mesh.materials[0] = mat
        for name in (TILE_UV, REGION_UV):
            if name not in mesh.uv_layers:
                mesh.uv_layers.new(name=name)
        if ICE_TINT not in mesh.color_attributes:
            mesh.color_attributes.new(name=ICE_TINT, type='BYTE_COLOR', domain='POINT')
        # Adding a layer can move the others, so look each up only once all exist.
        tile, cover = mesh.uv_layers[TILE_UV], mesh.uv_layers[REGION_UV]
        points = [obj.matrix_world @ vertex.co for vertex in mesh.vertices]
        for loop in mesh.loops:
            at = points[loop.vertex_index]
            tile.data[loop.index].uv = (at - origin).xy / ICE_TILE_M
            cover.data[loop.index].uv = region.uv(at)
        for at, color in zip(points, mesh.color_attributes[ICE_TINT].data):
            value = region.sample(tint, at)
            color.color = (*TRACK_TINT, 1) if obj in tracks else (value, value, value, 1)


def outpost_ice():
    # The waystones flank the trail in pairs, so follow the middle of each pair.
    rows = {}
    for obj in bpy.context.scene.objects:
        if obj.name.split('.')[0] == 'Waystone':
            x, y, _ = obj.matrix_world.translation
            rows.setdefault(round(y), []).append(x)
    trail = [(sum(xs) / len(xs), y) for y, xs in sorted(rows.items())]
    ice_sheet(
        'Ice shelf',
        [],
        ['Trail rise'],
        routes=[[COURTYARD, *trail, CAVERN_MOUTH], *COURTYARD_ROUTES],
        texels=(1536, 1024),
        extension_names=[worm_nest.OUTER_SHELF],
    )


def flats_ice():
    routes = [OVERLOOK_CLIMB]
    for name in WAGON_TRACKS:
        # Track vertices run along the road in left and right pairs.
        edge = [tuple(vertex.co.xy) for vertex in bpy.data.objects[name].data.vertices]
        routes.append(
            [((ax + bx) / 2, (ay + by) / 2) for (ax, ay), (bx, by) in zip(edge[::2], edge[1::2])]
        )
    ice_sheet(
        'Flats solid Floor',
        ['Flats solid Charon overlook'],
        WAGON_TRACKS,
        routes=routes,
        texels=(1024, 2048),
    )


def listening_flats():
    flats_ice()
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
