"""Author the shared Plutonian body builds as shape keys on the editable character.

A build varies torso, shoulder, and limb volume over one fixed joint layout.
Every part that shows the change carries a key of the same name, so the worn
mantle follows the body it covers and the exporter's joined mesh drives them
with one weight. Feet, hands, wrist bindings, gaiters, and the head carry no
key: their landmarks stay put for the ground, grips, holsters, and helmets.

The broad mantle has to fit inside every rigid body armour. Its growth is
therefore limited to the chest, where those shells leave room; the hem is
already flush with the field plates.
"""

from dataclasses import dataclass
from itertools import pairwise

# Heights are Blender rest-space Z metres. Limb volume ramps in above the
# landmark cuffs so the surface meets the wrist binding and gaiter unchanged.
ARM_RAMP = (0.85, 1.06)
LEG_RAMP = (0.29, 0.42)

ARM_CENTER_X = 0.39
LEG_CENTER_X = 0.15


@dataclass(frozen=True)
class Build:
    """One preset: (height, width factor, depth factor) sections plus limb scales."""

    torso: tuple
    arm: float
    # Metres the upper arm moves away from the midline over the fixed joint.
    shoulder_out: float
    leg: float


BUILDS = {
    'Broad': Build(
        torso=(
            (0.715, 1.0, 1.0),
            (1.11, 1.10, 1.01),
            (1.16, 1.0, 1.0),
        ),
        arm=1.24,
        shoulder_out=0.018,
        leg=1.12,
    ),
    'Slim': Build(
        torso=(
            (0.65, 0.84, 0.90),
            (0.715, 0.84, 0.90),
            (1.11, 0.84, 0.94),
            (1.185, 0.90, 0.95),
            (1.25, 0.95, 1.0),
        ),
        arm=0.80,
        shoulder_out=-0.010,
        leg=0.84,
    ),
}


def ramp(value, low, high):
    """Smoothstep, so the thickened limb has no visible shoulder at the cuff."""
    t = min(1.0, max(0.0, (value - low) / (high - low)))
    return t * t * (3 - 2 * t)


def section(sections, z):
    """Interpolate width and depth factors, holding the end sections."""
    if z <= sections[0][0]:
        return sections[0][1:]
    for (z0, x0, y0), (z1, x1, y1) in pairwise(sections):
        if z <= z1:
            t = (z - z0) / (z1 - z0)
            return x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
    return sections[-1][1:]


def limb(point, center_x, scale, out, weight):
    side = 1 if point.x > 0 else -1
    axis = side * center_x
    factor = 1 + (scale - 1) * weight
    point.x = axis + (point.x - axis) * factor + side * out * weight
    point.y *= factor


def shaped(part, point, build):
    """Return the rest-space position of one vertex under a build."""
    point = point.copy()
    if part in ('Torso', 'Mantle'):
        width, depth = section(build.torso, point.z)
        point.x *= width
        point.y *= depth
    elif part == 'Arm':
        limb(point, ARM_CENTER_X, build.arm, build.shoulder_out, ramp(point.z, *ARM_RAMP))
    elif part == 'Leg':
        limb(point, LEG_CENTER_X, build.leg, 0.0, ramp(point.z, *LEG_RAMP))
    return point


def add_builds(objects):
    """Replace the build keys on the character's shaped parts, at zero weight."""
    for obj in objects:
        part = obj.name.split('.')[0]
        if obj.type != 'MESH' or part not in ('Torso', 'Mantle', 'Arm', 'Leg'):
            continue
        obj.shape_key_clear()
        obj.shape_key_add(name='Basis', from_mix=False)
        to_local = obj.matrix_world.inverted()
        for name, build in BUILDS.items():
            key = obj.shape_key_add(name=name, from_mix=False)
            key.value = 0.0
            for vertex, target in zip(obj.data.vertices, key.data):
                target.co = to_local @ shaped(part, obj.matrix_world @ vertex.co, build)
