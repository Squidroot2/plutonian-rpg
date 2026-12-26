#!/usr/bin/env python3
"""Generate high-DPI faceted Power HUD icons into assets/ui/.

Produces transparent PNG sprites (4x the 38px logical HUD height, 152x152):
  - power_heal.png: faceted vitality cross inside an octagonal aperture
  - power_crystalline_ward.png: faceted crystal shield
  - power_second_wind.png: rising amber chevrons between wind streaks
  - power_mending.png: small vitality cross inside a renewing ring
  - power_crystal_bolt.png: faceted crystal shard streaking diagonally
  - power_frost_pulse.png: frost shards radiating from a broken ring
  - power_rime_bolt.png: six-armed rime burr shedding flakes
  - power_crystal_lance.png: long violet spear crossing the frame

Visual language mirrors scripts/ui/ranged_icons.py (faceted Plutonian geometry
with framed corner brackets) so the left Power slot and right ranged slots
belong to the same HUD family while staying distinct at 38x38 logical pixels.
Requires `rsvg-convert` on PATH.
"""

import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = ROOT / 'assets' / 'ui'

SCALE = 4
SIZE = 38 * SCALE  # 152

# Shared recessed slate tones (aligned with scripts/ui/ranged_icons.py)
SLATE_RECESS = '#091119'

# Heal palette: luminous emerald / mint-jade
HEAL_CORE = '#e6fff4'
HEAL_BRIGHT = '#72f5b8'
HEAL_MID = '#2bc47d'
HEAL_DARK = '#126641'
HEAL_GLOW = '#52eb9e'

# Crystalline Ward palette: pale violet crystal
WARD_CORE = '#f6f2ff'
WARD_BRIGHT = '#c9b8ff'
WARD_MID = '#8a72e0'
WARD_DEEP = '#45338c'

# Second Wind palette: warm stamina amber
WIND_CORE = '#fff8e0'
WIND_BRIGHT = '#ffd166'
WIND_MID = '#e09a2b'

# Crystal Bolt palette: electric frost / crystalline cyan-azure
BOLT_CORE = '#eefcff'
BOLT_BRIGHT = '#84e8ff'
BOLT_MID = '#2fa8e8'
BOLT_DEEP = '#195a96'
BOLT_GLOW = '#5ccfff'

# Rime palette (Frost Pulse and Rime Bolt): pale hoarfrost over dusk blue
RIME_CORE = '#ffffff'
RIME_BRIGHT = '#d3e8ff'
RIME_MID = '#8db4ea'
RIME_DEEP = '#3d5c9c'

# Crystal Lance palette: violet-cored crystal
LANCE_CORE = '#f6edff'
LANCE_BRIGHT = '#c9a2ff'
LANCE_MID = '#8a52ec'
LANCE_DEEP = '#4a2399'


def svg_wrap(width: int, height: int, defs: str, body: str) -> str:
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg"
     width="{width}" height="{height}"
     viewBox="0 0 {width} {height}">
  <defs>
    {defs}
  </defs>
  {body}
</svg>
"""


def corner_brackets(w: int, h: int, color: str, opacity: float = 0.85) -> str:
    """Subtle faceted corner brackets echoing Plutonian framed apertures."""
    m = 14
    arm = 16
    sw = 5
    return f"""
    <g stroke="{color}" stroke-width="{sw}" stroke-linecap="square" fill="none" opacity="{opacity}">
      <path d="M {m} {m + arm} L {m} {m} L {m + arm} {m}" />
      <path d="M {w - m - arm} {m} L {w - m} {m} L {w - m} {m + arm}" />
      <path d="M {m} {h - m - arm} L {m} {h - m} L {m + arm} {h - m}" />
      <path d="M {w - m - arm} {h - m} L {w - m} {h - m} L {w - m} {h - m - arm}" />
    </g>
    """


def power_heal() -> str:
    w = h = SIZE
    cx = cy = SIZE // 2
    defs = f"""
    <radialGradient id="healBloom" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{HEAL_GLOW}" stop-opacity="0.55" />
      <stop offset="55%" stop-color="{HEAL_MID}" stop-opacity="0.18" />
      <stop offset="100%" stop-color="{HEAL_MID}" stop-opacity="0.0" />
    </radialGradient>
    <linearGradient id="healCrossGrad" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{HEAL_CORE}" />
      <stop offset="48%" stop-color="{HEAL_BRIGHT}" />
      <stop offset="100%" stop-color="{HEAL_MID}" />
    </linearGradient>
    """
    # Bold faceted plus/cross silhouette with beveled outer tips
    cross_pts = (
        '64,34 88,34 94,40 94,58 '
        '112,58 118,64 118,88 112,94 '
        '94,94 94,112 88,118 64,118 '
        '58,112 58,94 40,94 34,88 '
        '34,64 40,58 58,58 58,40'
    )
    body = f"""
    <!-- Soft emerald bloom behind the emblem -->
    <circle cx="{cx}" cy="{cy}" r="62" fill="url(#healBloom)" />

    {corner_brackets(w, h, HEAL_MID, 0.9)}

    <!-- Faceted octagonal aperture ring -->
    <polygon points="56,24 96,24 128,56 128,96 96,128 56,128 24,96 24,56"
             fill="{SLATE_RECESS}" fill-opacity="0.72"
             stroke="{HEAL_BRIGHT}" stroke-width="5.5" stroke-linejoin="miter" />

    <!-- Bold faceted vitality cross -->
    <polygon points="{cross_pts}"
             fill="url(#healCrossGrad)" stroke="{HEAL_CORE}" stroke-width="3" stroke-linejoin="miter" />

    <!-- Lower-right bevel shadow facets for crisp geometric depth -->
    <polygon points="76,76 118,76 118,88 112,94 94,94 94,112 88,118 76,118"
             fill="{HEAL_DARK}" opacity="0.38" />

    <!-- Luminous inner diamond core -->
    <polygon points="{cx},54 98,{cy} {cx},98 54,{cy}"
             fill="{HEAL_CORE}" opacity="0.92" />
    """
    return svg_wrap(w, h, defs, body)


def bloom(name: str, color: str) -> str:
    """Radial glow that lifts an emblem off the dark HUD slot."""
    return f"""
    <radialGradient id="{name}" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{color}" stop-opacity="0.55" />
      <stop offset="55%" stop-color="{color}" stop-opacity="0.18" />
      <stop offset="100%" stop-color="{color}" stop-opacity="0.0" />
    </radialGradient>
    """


def power_crystalline_ward() -> str:
    w = h = SIZE
    cx = cy = SIZE // 2
    body = f"""
    <circle cx="{cx}" cy="{cy}" r="66" fill="url(#wardBloom)" />

    {corner_brackets(w, h, WARD_MID, 0.9)}

    <!-- Kite shield silhouette, split into four lit facets -->
    <polygon points="76,22 122,40 116,90 76,132 36,90 30,40"
             fill="{SLATE_RECESS}" fill-opacity="0.72"
             stroke="{WARD_BRIGHT}" stroke-width="6" stroke-linejoin="miter" />
    <polygon points="76,36 76,72 44,64 42,49" fill="{WARD_CORE}" />
    <polygon points="76,36 110,49 108,64 76,72" fill="{WARD_BRIGHT}" />
    <polygon points="44,64 76,72 76,114 48,85" fill="{WARD_MID}" />
    <polygon points="108,64 104,85 76,114 76,72" fill="{WARD_DEEP}" />

    <!-- Bright facet seams -->
    <g stroke="{WARD_CORE}" stroke-width="3" fill="none" opacity="0.9">
      <path d="M 76 36 L 76 114" />
      <path d="M 44 64 L 76 72 L 108 64" />
    </g>
    """
    return svg_wrap(w, h, bloom('wardBloom', WARD_MID), body)


def power_second_wind() -> str:
    w = h = SIZE
    cx = cy = SIZE // 2
    body = f"""
    <circle cx="{cx}" cy="{cy}" r="66" fill="url(#windBloom)" />

    {corner_brackets(w, h, WIND_MID, 0.9)}

    <!-- Three chevrons rising and brightening toward the top -->
    <polygon points="76,26 112,62 112,82 76,46 40,82 40,62" fill="{WIND_CORE}" />
    <polygon points="76,56 112,92 112,110 76,74 40,110 40,92" fill="{WIND_BRIGHT}" />
    <polygon points="76,84 106,114 106,128 76,98 46,128 46,114" fill="{WIND_MID}" />

    <!-- Wind streaks climbing alongside -->
    <g stroke="{WIND_BRIGHT}" stroke-width="5.5" stroke-linecap="square" opacity="0.75">
      <line x1="26" y1="104" x2="26" y2="62" />
      <line x1="126" y1="104" x2="126" y2="62" />
    </g>
    """
    return svg_wrap(w, h, bloom('windBloom', WIND_MID), body)


def power_mending() -> str:
    w = h = SIZE
    cx = cy = SIZE // 2
    body = f"""
    <circle cx="{cx}" cy="{cy}" r="66" fill="url(#mendBloom)" />

    {corner_brackets(w, h, HEAL_MID, 0.9)}

    <!-- Two arrowed arcs chase each other: healing that keeps coming -->
    <g fill="none" stroke="{HEAL_BRIGHT}" stroke-width="8">
      <path d="M 32 84 A 45 45 0 0 1 106 43" />
      <path d="M 120 68 A 45 45 0 0 1 46 109" />
    </g>
    <polygon points="98,26 124,50 92,60" fill="{HEAL_CORE}" />
    <polygon points="54,126 28,102 60,92" fill="{HEAL_CORE}" />

    <!-- Vitality cross, smaller than Heal's -->
    <polygon points="68,50 84,50 84,68 102,68 102,84 84,84 84,102 68,102 68,84 50,84 50,68 68,68"
             fill="{HEAL_CORE}" stroke="{HEAL_MID}" stroke-width="3" stroke-linejoin="miter" />
    """
    return svg_wrap(w, h, bloom('mendBloom', HEAL_MID), body)


def power_crystal_bolt() -> str:
    w = h = SIZE
    cx = cy = SIZE // 2
    defs = f"""
    <radialGradient id="boltBloom" cx="56%" cy="44%" r="54%">
      <stop offset="0%" stop-color="{BOLT_GLOW}" stop-opacity="0.58" />
      <stop offset="55%" stop-color="{BOLT_MID}" stop-opacity="0.20" />
      <stop offset="100%" stop-color="{BOLT_MID}" stop-opacity="0.0" />
    </radialGradient>
    <linearGradient id="boltBodyGrad" x1="100%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{BOLT_CORE}" />
      <stop offset="45%" stop-color="{BOLT_BRIGHT}" />
      <stop offset="100%" stop-color="{BOLT_MID}" />
    </linearGradient>
    """
    body = f"""
    <!-- Soft frost bloom behind the streaking shard -->
    <circle cx="82" cy="70" r="62" fill="url(#boltBloom)" />

    {corner_brackets(w, h, BOLT_MID, 0.9)}

    <!-- Subtle recessed diamond frame (distinct from Heal's octagon) -->
    <polygon points="{cx},22 130,{cy} {cx},130 22,{cy}"
             fill="{SLATE_RECESS}" fill-opacity="0.64"
             stroke="{BOLT_MID}" stroke-width="4.5" stroke-linejoin="miter" opacity="0.85" />

    <!-- Trailing crystalline speed streaks (bottom-left wake) -->
    <g stroke-linecap="square" fill="none">
      <line x1="26" y1="104" x2="54" y2="76" stroke="{BOLT_BRIGHT}" stroke-width="5.5" opacity="0.75" />
      <line x1="48" y1="126" x2="76" y2="98" stroke="{BOLT_BRIGHT}" stroke-width="5.5" opacity="0.75" />
    </g>

    <!-- Main faceted crystal spear/bolt streaking from bottom-left to top-right -->
    <polygon points="126,26 102,82 78,86 30,122 66,74 70,50"
             fill="url(#boltBodyGrad)" stroke="{BOLT_CORE}" stroke-width="3" stroke-linejoin="miter" />

    <!-- Upper-left lit crystal facet -->
    <polygon points="126,26 70,50 66,74 86,66"
             fill="{BOLT_CORE}" opacity="0.62" />

    <!-- Lower-right shaded crystal facet -->
    <polygon points="126,26 102,82 78,86 86,66"
             fill="{BOLT_DEEP}" opacity="0.45" />

    <!-- Razor-bright inner crystal spine -->
    <polygon points="118,34 86,58 52,100 94,66"
             fill="{BOLT_CORE}" opacity="0.96" />

    <!-- Small flanking crystal splinters near the tip -->
    <polygon points="62,36 74,30 68,42" fill="{BOLT_BRIGHT}" opacity="0.9" />
    <polygon points="116,90 122,78 110,84" fill="{BOLT_BRIGHT}" opacity="0.9" />
    """
    return svg_wrap(w, h, defs, body)


def bloom(name: str, bright: str, mid: str) -> str:
    return f"""
    <radialGradient id="{name}" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{bright}" stop-opacity="0.50" />
      <stop offset="55%" stop-color="{mid}" stop-opacity="0.18" />
      <stop offset="100%" stop-color="{mid}" stop-opacity="0.0" />
    </radialGradient>
    """


def spoke(
    cx: float, cy: float, degrees: float, points: str, fill: str, opacity: float = 1.0
) -> str:
    """A facet drawn pointing up from the origin, turned to `degrees` about the centre."""
    return (
        f'<polygon points="{points}" fill="{fill}" opacity="{opacity}" '
        f'transform="translate({cx} {cy}) rotate({degrees})" />'
    )


def power_frost_pulse() -> str:
    w = h = SIZE
    c = SIZE // 2
    shards = ''
    for index in range(8):
        reach = 56 if index % 2 == 0 else 47
        turn = index * 45
        shards += spoke(c, c, turn, f'0,-{reach} 9,-33 0,-26 -9,-33', RIME_BRIGHT)
        shards += spoke(c, c, turn, f'0,-{reach} 9,-33 0,-26', RIME_DEEP, 0.55)
    body = f"""
    <circle cx="{c}" cy="{c}" r="64" fill="url(#pulseBloom)" />
    {corner_brackets(w, h, RIME_MID, 0.9)}
    <!-- Shards thrown outward past the ring -->
    {shards}
    <circle cx="{c}" cy="{c}" r="25" fill="{SLATE_RECESS}" fill-opacity="0.8"
            stroke="{RIME_MID}" stroke-width="5" />
    <!-- The caster at the still centre -->
    <polygon points="{c},{c - 13} {c + 11},{c} {c},{c + 13} {c - 11},{c}" fill="{RIME_CORE}" />
    """
    return svg_wrap(w, h, bloom('pulseBloom', RIME_BRIGHT, RIME_MID), body)


def power_rime_bolt() -> str:
    w = h = SIZE
    cx, cy = 88, 64
    needles = ''
    for index in range(6):
        turn = index * 60 + 45
        needles += spoke(cx, cy, turn, '0,-42 8,-14 0,0 -8,-14', RIME_BRIGHT)
        needles += spoke(cx, cy, turn, '0,-42 8,-14 0,0', RIME_DEEP, 0.5)
        needles += spoke(cx, cy, turn, '0,-20 13,-31 4,-14', RIME_MID)
        needles += spoke(cx, cy, turn, '0,-20 -13,-31 -4,-14', RIME_MID)
    body = f"""
    <circle cx="{cx - 6}" cy="{cy + 6}" r="62" fill="url(#rimeBloom)" />
    {corner_brackets(w, h, RIME_MID, 0.9)}
    <!-- Flakes shed along the flight path -->
    <polygon points="52,94 60,102 52,110 44,102" fill="{RIME_BRIGHT}" opacity="0.95" />
    <polygon points="37,110 43,116 37,122 31,116" fill="{RIME_MID}" opacity="0.9" />
    <polygon points="34,90 39,95 34,100 29,95" fill="{RIME_MID}" opacity="0.75" />
    <!-- Six-armed frost burr -->
    {needles}
    <circle cx="{cx}" cy="{cy}" r="11" fill="{RIME_CORE}" />
    """
    return svg_wrap(w, h, bloom('rimeBloom', RIME_BRIGHT, RIME_MID), body)


def power_crystal_lance() -> str:
    w = h = SIZE
    c = SIZE // 2
    body = f"""
    <circle cx="{c}" cy="{c}" r="64" fill="url(#lanceBloom)" />
    {corner_brackets(w, h, LANCE_MID, 0.9)}
    <!-- Drawn pointing up, then laid along the same diagonal as Crystal Bolt -->
    <g transform="translate({c} {c}) rotate(45)">
      <line x1="-19" y1="18" x2="-19" y2="54" stroke="{LANCE_MID}" stroke-width="5" opacity="0.8" />
      <line x1="19" y1="18" x2="19" y2="54" stroke="{LANCE_MID}" stroke-width="5" opacity="0.8" />
      <polygon points="0,-8 6,2 4,76 0,82 -4,76 -6,2" fill="{LANCE_BRIGHT}" />
      <polygon points="0,-20 24,14 5,2" fill="{LANCE_MID}" />
      <polygon points="0,-20 -24,14 -5,2" fill="{LANCE_MID}" />
      <polygon points="0,-82 14,-30 0,6 -14,-30" fill="{LANCE_BRIGHT}"
               stroke="{LANCE_CORE}" stroke-width="2.5" stroke-linejoin="miter" />
      <polygon points="0,-82 14,-30 0,6" fill="{LANCE_DEEP}" opacity="0.6" />
      <polygon points="0,-74 4,-30 0,-6 -4,-30" fill="{LANCE_CORE}" />
    </g>
    """
    return svg_wrap(w, h, bloom('lanceBloom', LANCE_BRIGHT, LANCE_MID), body)


ICONS = [
    ('power_heal.png', SIZE, SIZE, power_heal),
    ('power_crystalline_ward.png', SIZE, SIZE, power_crystalline_ward),
    ('power_second_wind.png', SIZE, SIZE, power_second_wind),
    ('power_mending.png', SIZE, SIZE, power_mending),
    ('power_crystal_bolt.png', SIZE, SIZE, power_crystal_bolt),
    ('power_frost_pulse.png', SIZE, SIZE, power_frost_pulse),
    ('power_rime_bolt.png', SIZE, SIZE, power_rime_bolt),
    ('power_crystal_lance.png', SIZE, SIZE, power_crystal_lance),
]


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        for filename, width, height, builder in ICONS:
            svg_path = tmp_path / f'{filename}.svg'
            png_path = OUT_DIR / filename
            svg_path.write_text(builder(), encoding='utf-8')
            subprocess.run(
                [
                    'rsvg-convert',
                    '--width',
                    str(width),
                    '--height',
                    str(height),
                    '--output',
                    str(png_path),
                    str(svg_path),
                ],
                check=True,
            )
            print(f'Wrote {png_path.relative_to(ROOT)} ({width}x{height})')


if __name__ == '__main__':
    main()
