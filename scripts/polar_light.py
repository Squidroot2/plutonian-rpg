"""Bake the two Bevy cubemaps from the shipped sky (NumPy and Pillow)."""

import io
import json
import struct
from pathlib import Path

import numpy as np
from PIL import Image

ASSETS = Path(__file__).resolve().parents[1] / 'assets'
SPECULAR_SIZE = 32
DIFFUSE_SIZE = 8


def panorama():
    with (ASSETS / 'models/outpost.glb').open('rb') as source:
        source.seek(12)
        size, kind = struct.unpack('<I4s', source.read(8))
        assert kind == b'JSON'
        model = json.loads(source.read(size))
        (sky,) = [
            image for image in model['images'] if image['name'].split('.')[0] == 'Polar night'
        ]
        view = model['bufferViews'][sky['bufferView']]
        source.seek(8 + view.get('byteOffset', 0), 1)
        image = Image.open(io.BytesIO(source.read(view['byteLength'])))
        srgb = np.asarray(image.convert('RGB'), dtype=np.float32) / 255
        return np.where(srgb <= 0.04045, srgb / 12.92, ((srgb + 0.055) / 1.055) ** 2.4)


def sky_samples(rgb):
    # Equal solid angles in longitude and sin(elevation). Average in linear
    # light first so small bright stars contribute without becoming pin lights.
    height, width, _ = rgb.shape
    bins = 256
    rows = 64
    bands = np.array_split(rgb.reshape(height, bins, width // bins, 3).mean(2), rows)
    sky = np.stack([band.mean(0) for band in bands])
    y, az = np.meshgrid(
        (np.arange(128) + 0.5) / 64 - 1, (np.arange(bins) + 0.5) * 2 * np.pi / bins, indexing='ij'
    )
    radius = np.sqrt(1 - y * y)
    # Bevy flips world Z for cube sampling, so panorama u=0 maps to cube +Z.
    directions = np.stack([radius * np.sin(az), y, radius * np.cos(az)], axis=-1)
    elevation = np.degrees(np.arcsin(y))
    row = np.clip((60 - elevation) * rows / 72, 0, rows - 1).astype(int)
    colors = sky[row, np.arange(bins)]
    colors[elevation < -12] = 0
    return directions.reshape(-1, 3).astype('f'), colors.reshape(-1, 3)


def cube_normals(size):
    t = (np.arange(size) + 0.5) * 2 / size - 1
    u, v = np.meshgrid(t, t)
    one = np.ones_like(u)
    faces = [(one, -v, -u), (-one, -v, u), (u, one, v), (u, -one, -v), (u, -v, one), (-u, -v, -one)]
    normals = np.array(faces).transpose(0, 2, 3, 1).reshape(-1, 3)
    return (normals / np.linalg.norm(normals, axis=1, keepdims=True)).astype('f')


def convolve(samples, size, roughness=None):
    directions, colors = samples
    normals = cube_normals(size)
    pixels = []
    for start in range(0, len(normals), 128):
        cosine = np.maximum(normals[start : start + 128] @ directions.T, 0)
        weights = cosine
        if roughness is not None:
            # GGX with V=N. Constant factors cancel when normalizing each lobe.
            halfway_squared = (1 + cosine) / 2
            weights = cosine / (1 + halfway_squared * (roughness**4 - 1)) ** 2
        pixels.append((weights @ colors) / weights.sum(axis=1, keepdims=True))
    linear = np.concatenate(pixels)
    srgb = np.where(linear <= 0.0031308, 12.92 * linear, 1.055 * linear ** (1 / 2.4) - 0.055)
    rgba = np.column_stack((srgb, np.ones(len(srgb))))
    return np.rint(rgba * 255).astype('uint8').tobytes()


if __name__ == '__main__':
    samples = sky_samples(panorama())
    output = ASSETS / 'lighting'
    output.mkdir(exist_ok=True)
    (output / 'polar-diffuse.rgba8').write_bytes(convolve(samples, DIFFUSE_SIZE))
    last = SPECULAR_SIZE.bit_length() - 1
    (output / 'polar-specular.rgba8').write_bytes(
        b''.join(
            convolve(samples, SPECULAR_SIZE >> level, max(0.22, level / last))
            for level in range(last + 1)
        )
    )
