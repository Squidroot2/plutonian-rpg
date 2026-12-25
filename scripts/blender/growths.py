"""Procedural Blender art for reusable Plutonian head crystalline growths.

Each growth is authored in character rest space against the shared Plutonian
cranium, then converted into the exported `head` bone rest frame so an identity
local transform mounts it cleanly on the animated head bone.
"""

import math

import bpy
from asset_helpers import material
from mathutils import Matrix, Vector

LOW_CLUSTER = 'growth_low_cluster'
SWEPT_FAN = 'growth_swept_fan'
TALL_CREST = 'growth_tall_crest'
SPLIT_CROWN = 'growth_split_crown'
ASYMMETRIC_RIDGE = 'growth_asymmetric_ridge'
NARROW_FAN = 'growth_narrow_fan'
BROAD_FAN = 'growth_broad_fan'

NAMES = (
    LOW_CLUSTER,
    SWEPT_FAN,
    TALL_CREST,
    SPLIT_CROWN,
    ASYMMETRIC_RIDGE,
    NARROW_FAN,
    BROAD_FAN,
)

# Shared Plutonian cranium ellipsoid in Blender rest space (Z up, facing -Y).
CRANIUM_CENTER = Vector((0.0, 0.0, 1.55))
CRANIUM_RADII = Vector((0.38, 0.26, 0.40))

# Canonical tintable material name checked by `plutonian-assets` and tinted at
# runtime by the appearance binder.
PRIMARY_MATERIAL_NAME = 'Crystalline growth'

# A faint inner light keeps the outline readable where no lamp reaches,
# while staying far dimmer than the eyes and horn lights.
FACET_GLOW = 0.30


def growth_materials():
    """Return the shared tintable crystal, recessed facet, and basal collar materials."""
    primary = material(
        PRIMARY_MATERIAL_NAME, (0.38, 0.48, 0.54), FACET_GLOW, metal=0.14, roughness=0.42
    )
    accent = material('Growth inner facet', (0.22, 0.34, 0.40), metal=0.22, roughness=0.34)
    collar = material('Growth basal ridge', (0.08, 0.14, 0.19), metal=0.18, roughness=0.56)
    return primary, accent, collar


def skull_root(direction, inset=0.026):
    """Return a point rooted `inset` metres inside the cranium along `direction`."""
    unit = Vector(direction).normalized()
    surface = Vector(
        (
            CRANIUM_CENTER.x + CRANIUM_RADII.x * unit.x,
            CRANIUM_CENTER.y + CRANIUM_RADII.y * unit.y,
            CRANIUM_CENTER.z + CRANIUM_RADII.z * unit.z,
        )
    )
    normal = Vector(
        (
            unit.x / CRANIUM_RADII.x,
            unit.y / CRANIUM_RADII.y,
            unit.z / CRANIUM_RADII.z,
        )
    ).normalized()
    return surface - normal * inset


def crystal_prism(
    name,
    base,
    direction,
    length,
    rx,
    ry,
    materials,
    *,
    sides=6,
    twist_deg=0.0,
    collar_ratio=0.22,
    shoulder_ratio=0.70,
    shoulder_scale=0.82,
    tip_skew=(0.14, -0.06),
):
    """Build a faceted mineral prism rooted at `base` pointing along `direction`."""
    axis = Vector(direction).normalized()
    up_ref = Vector((0.0, 1.0, 0.0)) if abs(axis.y) < 0.92 else Vector((1.0, 0.0, 0.0))
    tangent_x = up_ref.cross(axis).normalized()
    tangent_y = axis.cross(tangent_x).normalized()
    twist = math.radians(twist_deg)
    cos_t, sin_t = math.cos(twist), math.sin(twist)
    bx = tangent_x * cos_t + tangent_y * sin_t
    by = -tangent_x * sin_t + tangent_y * cos_t

    base_vec = Vector(base)
    angles = [math.tau * i / sides for i in range(sides)]
    # Slight radial irregularity gives a mineral cleavage feel without noise.
    radial_profile = [1.0 + 0.08 * math.cos(2 * a + 0.5) for a in angles]

    def ring(z_frac, scale_x, scale_y):
        center = base_vec + axis * (length * z_frac)
        return [
            center + bx * (math.cos(a) * rx * scale_x * rp) + by * (math.sin(a) * ry * scale_y * rp)
            for a, rp in zip(angles, radial_profile)
        ]

    r0 = ring(0.0, 0.88, 0.88)
    r1 = ring(collar_ratio, 1.04, 1.04)
    r2 = ring(shoulder_ratio, shoulder_scale, shoulder_scale)
    bottom_cap = base_vec
    apex = base_vec + axis * length + bx * (rx * tip_skew[0]) + by * (ry * tip_skew[1])

    vertices = [tuple(bottom_cap), *map(tuple, r0), *map(tuple, r1), *map(tuple, r2), tuple(apex)]
    faces = []
    face_mats = []
    apex_index = len(vertices) - 1
    for i in range(sides):
        nxt = (i + 1) % sides
        a0, b0 = 1 + i, 1 + nxt
        a1, b1 = 1 + sides + i, 1 + sides + nxt
        a2, b2 = 1 + 2 * sides + i, 1 + 2 * sides + nxt
        # Bottom cap & basal collar (socket into the cranium).
        faces.append((0, b0, a0))
        face_mats.append(2)
        faces.append((a0, b0, b1, a1))
        face_mats.append(2)
        # Main faceted body and chiseled tip; keep the majority on the tintable primary material.
        body_mat = 1 if i == sides - 1 else 0
        tip_mat = 1 if i == sides // 2 else 0
        faces.append((a1, b1, b2, a2))
        face_mats.append(body_mat)
        faces.append((a2, b2, apex_index))
        face_mats.append(tip_mat)

    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    for mat in materials:
        mesh.materials.append(mat)
    for poly, mat_idx in zip(mesh.polygons, face_mats):
        poly.material_index = mat_idx
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def low_cluster():
    """Low, wide crystal cluster hugging the upper-rear crown behind the sensory horns."""
    mats = growth_materials()
    specs = [
        # Broad central-crown anchor crystal (reads clearly from front and rear)
        ('Cluster center', (0.0, 0.24, 0.97), (0.0, 0.22, 0.97), 0.23, 0.082, 0.064, 0),
        # Inner flanking pair framing the crown between and just behind the horns
        ('Cluster inner left', (-0.34, 0.34, 0.88), (-0.42, 0.32, 0.85), 0.21, 0.070, 0.056, 18),
        ('Cluster inner right', (0.34, 0.34, 0.88), (0.42, 0.32, 0.85), 0.21, 0.070, 0.056, -18),
        # Broad outer-rear wings extending well past the horn plane for width
        ('Cluster outer left', (-0.66, 0.46, 0.59), (-0.78, 0.44, 0.44), 0.23, 0.064, 0.052, 25),
        ('Cluster outer right', (0.66, 0.46, 0.59), (0.78, 0.44, 0.44), 0.23, 0.064, 0.052, -25),
        # Low nape buttresses for strong rear silhouette
        ('Cluster nape left', (-0.28, 0.68, 0.68), (-0.34, 0.76, 0.55), 0.18, 0.058, 0.048, 12),
        ('Cluster nape right', (0.28, 0.68, 0.68), (0.34, 0.76, 0.55), 0.18, 0.058, 0.048, -12),
    ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
        )


def swept_fan():
    """Swept-back layered crystal fan flaring behind the crown."""
    mats = growth_materials()
    specs = [
        # Tall central spine blade sweeping back
        ('Fan spine', (0.0, 0.18, 0.98), (0.0, 0.78, 0.62), 0.36, 0.046, 0.064, 0),
        # Upper flanking fan blades
        ('Fan upper left', (-0.20, 0.24, 0.95), (-0.34, 0.76, 0.55), 0.33, 0.042, 0.056, 14),
        ('Fan upper right', (0.20, 0.24, 0.95), (0.34, 0.76, 0.55), 0.33, 0.042, 0.056, -14),
        # Mid fan blades flaring wider behind the horns
        ('Fan mid left', (-0.42, 0.44, 0.80), (-0.56, 0.74, 0.37), 0.29, 0.040, 0.052, 22),
        ('Fan mid right', (0.42, 0.44, 0.80), (0.56, 0.74, 0.37), 0.29, 0.040, 0.052, -22),
        # Lower rear feathers anchoring the fan into the occiput
        ('Fan lower left', (-0.26, 0.66, 0.70), (-0.40, 0.84, 0.36), 0.24, 0.036, 0.046, 10),
        ('Fan lower right', (0.26, 0.66, 0.70), (0.40, 0.84, 0.36), 0.24, 0.036, 0.046, -10),
    ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
            shoulder_ratio=0.72,
            shoulder_scale=0.76,
        )


def tall_crest():
    """High central sagittal crest rising cleanly between the sensory horns."""
    mats = growth_materials()
    specs = [
        # Fore-crown blade (behind the brow, centered between the horns)
        ('Crest fore', (0.0, -0.34, 0.94), (0.0, -0.18, 0.98), 0.22, 0.038, 0.056, 0),
        # Tallest apex blade
        ('Crest peak', (0.0, -0.04, 1.00), (0.0, 0.08, 0.99), 0.38, 0.048, 0.072, 0),
        # Mid-crown dorsal blade
        ('Crest mid', (0.0, 0.24, 0.97), (0.0, 0.34, 0.94), 0.34, 0.044, 0.066, 0),
        # Rear crown blade
        ('Crest rear', (0.0, 0.50, 0.86), (0.0, 0.58, 0.81), 0.27, 0.040, 0.058, 0),
        # Occipital tail spur
        ('Crest tail', (0.0, 0.74, 0.67), (0.0, 0.82, 0.57), 0.19, 0.034, 0.048, 0),
    ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
            shoulder_ratio=0.74,
            shoulder_scale=0.72,
            tip_skew=(0.0, 0.18),
        )


def split_crown():
    """Twin parted crystal crowns rising on either side of an open central valley."""
    mats = growth_materials()
    for side, tag in ((-1, 'left'), (1, 'right')):
        # Primary spire per side, seated just behind the horn line and angling up/out
        crystal_prism(
            f'Split primary {tag}',
            skull_root((side * 0.42, 0.36, 0.83)),
            (side * 0.46, 0.24, 0.85),
            0.33,
            0.052,
            0.056,
            mats,
            sides=6,
            twist_deg=side * 16,
            shoulder_scale=0.78,
        )
        # Secondary outer spire framing the cheek/rear silhouette
        crystal_prism(
            f'Split outer {tag}',
            skull_root((side * 0.62, 0.46, 0.64)),
            (side * 0.68, 0.38, 0.62),
            0.25,
            0.044,
            0.048,
            mats,
            sides=5,
            twist_deg=side * 28,
            shoulder_scale=0.76,
        )
        # Rear support prism behind the primary spire
        crystal_prism(
            f'Split rear {tag}',
            skull_root((side * 0.36, 0.64, 0.68)),
            (side * 0.42, 0.62, 0.66),
            0.22,
            0.042,
            0.046,
            mats,
            sides=5,
            twist_deg=side * -12,
            shoulder_scale=0.80,
        )


def asymmetric_ridge():
    """Low, stocky asymmetric diagonal ridge sweeping from left-crown to right-occiput."""
    mats = growth_materials()
    specs = [
        # Small low left-fore nub (keeps the left silhouette noticeably lower)
        ('Ridge lead', (-0.22, -0.02, 0.98), (-0.12, 0.08, 0.99), 0.12, 0.040, 0.042, 12),
        # Mid-crown rising step angling toward the right side
        ('Ridge inner', (0.04, 0.16, 0.98), (0.18, 0.20, 0.96), 0.20, 0.056, 0.054, -10),
        # Dominant right-crown slab (bold asymmetric peak clear from front and rear)
        ('Ridge peak', (0.32, 0.36, 0.88), (0.46, 0.30, 0.84), 0.30, 0.068, 0.060, -22),
        # Right-rear shoulder prism flaring out on one side only
        ('Ridge shoulder', (0.58, 0.48, 0.66), (0.72, 0.44, 0.54), 0.25, 0.058, 0.050, -30),
        # Right-occiput buttress
        ('Ridge buttress', (0.38, 0.68, 0.63), (0.48, 0.70, 0.53), 0.19, 0.050, 0.046, -15),
    ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
            shoulder_scale=0.84,
        )


def narrow_fan():
    """Upright, narrow vertical fan of slender crystal spires on the upper-rear crown."""
    mats = growth_materials()
    specs = [
        # Tall central upright spire
        ('Narrow fan center', (0.0, 0.26, 0.96), (0.0, 0.18, 0.98), 0.38, 0.042, 0.046, 0),
        # Tightly gathered inner flanking spires
        ('Narrow fan inner left', (-0.18, 0.30, 0.94), (-0.20, 0.24, 0.95), 0.33, 0.036, 0.040, 10),
        ('Narrow fan inner right', (0.18, 0.30, 0.94), (0.20, 0.24, 0.95), 0.33, 0.036, 0.040, -10),
        # Slender outer vertical blades staying narrower than the horns
        ('Narrow fan outer left', (-0.34, 0.42, 0.84), (-0.36, 0.34, 0.87), 0.26, 0.032, 0.036, 18),
        ('Narrow fan outer right', (0.34, 0.42, 0.84), (0.36, 0.34, 0.87), 0.26, 0.032, 0.036, -18),
    ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
            shoulder_ratio=0.76,
            shoulder_scale=0.74,
        )


def broad_fan():
    """Low half-disc of broad blades spreading sideways behind the horns."""
    mats = growth_materials()
    specs = [('Broad fan center', (0.0, 0.40, 0.92), (0.0, 0.34, 0.94), 0.17, 0.074, 0.036, 0)]
    for side, tag in ((-1, 'left'), (1, 'right')):
        specs += [
            (
                f'Broad fan inner {tag}',
                (side * 0.30, 0.44, 0.85),
                (side * 0.44, 0.34, 0.83),
                0.21,
                0.070,
                0.034,
                0,
            ),
            (
                f'Broad fan outer {tag}',
                (side * 0.56, 0.48, 0.67),
                (side * 0.84, 0.34, 0.42),
                0.25,
                0.066,
                0.034,
                0,
            ),
            (
                f'Broad fan low {tag}',
                (side * 0.72, 0.50, 0.46),
                (side * 0.93, 0.34, 0.06),
                0.19,
                0.058,
                0.032,
                0,
            ),
        ]
    for name, root_dir, grow_dir, length, rx, ry, twist in specs:
        crystal_prism(
            name,
            skull_root(root_dir),
            grow_dir,
            length,
            rx,
            ry,
            mats,
            sides=6,
            twist_deg=twist,
            shoulder_scale=0.90,
        )


BUILDERS = {
    LOW_CLUSTER: low_cluster,
    SWEPT_FAN: swept_fan,
    TALL_CREST: tall_crest,
    SPLIT_CROWN: split_crown,
    ASYMMETRIC_RIDGE: asymmetric_ridge,
    NARROW_FAN: narrow_fan,
    BROAD_FAN: broad_fan,
}


def build(name, head_frame):
    """Build one growth in character rest space and convert it into the `head` frame."""
    BUILDERS[name]()
    bpy.context.view_layer.update()
    # Apply the inverse exported `head` rest transform so identity local
    # transform places the growth accurately on the animated head bone.
    frame = Matrix(head_frame)
    for obj in list(bpy.context.scene.objects):
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['growth_bone'] = 'head'
    bpy.context.scene['growth_style'] = name
    bpy.context.view_layer.update()
