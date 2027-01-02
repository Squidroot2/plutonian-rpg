#!/usr/bin/env python3
"""Generate high-DPI consumable HUD icons into assets/ui/.

Produces transparent PNG sprites (4x the 38px logical HUD height, 152x152):
  - consumable_healing_potion.png: a round-bottomed flask of red remedy
    with a corked neck
  - consumable_methane_bomb.png: a riveted canister with a glowing amber-orange
    tholin resin band and spark igniter collar
  - consumable_frost_bomb.png: a membrane-wrapped cryo orb studded with pale
    luminous frost crystal shards
  - consumable_jaw_trap.png: open toothed chitin jaws around a cold phosphor plate
  - consumable_methane_trip_mine.png: a squat resin charge with cords strung to
    two floor pegs

The flask keeps a smooth, rounded silhouette on purpose:
consumables are physical supplies carried in the bag,
never Powers, so the glyph must not reuse a Power's faceted shape
(see scripts/ui/power_icons.py).
Requires `rsvg-convert` on PATH.
"""

import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = ROOT / 'assets' / 'ui'

SCALE = 4
SIZE = 38 * SCALE  # 152

# Shared recessed slate tone (aligned with scripts/ui/power_icons.py)
SLATE_RECESS = '#091119'

# Cork palette: warm amber (aligned with scripts/ui/ranged_icons.py)
CORK_BRIGHT = '#f5b856'
CORK_DARK = '#593610'

# Glass and remedy palette: pale cyan glass over a warm red liquid
GLASS_LIGHT = '#d9f6f8'
GLASS_MID = '#8fd4de'
LIQUID_CORE = '#ffe3d6'
LIQUID_BRIGHT = '#ff8a7a'
LIQUID_MID = '#e34a5a'
LIQUID_DARK = '#8f2333'

# Methane bomb palette: dark salvaged alloy with warm amber-orange resin glow
ALLOY_LIGHT = '#98a6b0'
ALLOY_MID = '#48545e'
ALLOY_DARK = '#202830'
METHANE_CORE = '#fff0c2'
METHANE_BRIGHT = '#ff9c38'
METHANE_MID = '#e05818'
METHANE_DARK = '#7a250b'

# Frost bomb palette: deep indigo membrane with luminous pale-cyan frost shards
MEMBRANE_LIGHT = '#627c9e'
MEMBRANE_MID = '#2c3d59'
MEMBRANE_DARK = '#152033'
FROST_CORE = '#f0fcff'
FROST_BRIGHT = '#9be8ff'
FROST_MID = '#4bb6e6'
FROST_DARK = '#1e5c82'

# Trap palette: pale centiworm chitin teeth, a cold phosphor plate, basalt cord
CHITIN_LIGHT = '#f2e6c8'
CHITIN_DARK = '#a8946a'
PHOSPHOR_CORE = '#dffff6'
PHOSPHOR_BRIGHT = '#5fe6c6'
PHOSPHOR_DARK = '#1f7a68'
CORD_LIGHT = '#c49a7c'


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


def healing_potion() -> str:
    w = h = SIZE
    defs = f"""
    <linearGradient id="liquidGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{LIQUID_BRIGHT}" />
      <stop offset="55%" stop-color="{LIQUID_MID}" />
      <stop offset="100%" stop-color="{LIQUID_DARK}" />
    </linearGradient>
    <linearGradient id="corkGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{CORK_BRIGHT}" />
      <stop offset="100%" stop-color="{CORK_DARK}" />
    </linearGradient>
    """
    body = f"""
    {corner_brackets(w, h, GLASS_MID, 0.9)}

    <!-- Round-bottomed flask body: a smooth belly, never a faceted frame -->
    <path d="M64 40 L64 72 C48 84 38 98 38 114 A38 38 0 0 0 114 114
             C114 98 104 84 88 72 L88 40 Z"
          fill="{SLATE_RECESS}" fill-opacity="0.72"
          stroke="{GLASS_LIGHT}" stroke-width="4" stroke-linejoin="round" />

    <!-- Remedy liquid filling the belly, its surface below the neck -->
    <path d="M50 96 L102 96 C110 104 114 108 114 114 A38 38 0 0 1 38 114
             C38 108 42 104 50 96 Z"
          fill="url(#liquidGrad)" />
    <ellipse cx="76" cy="128" rx="26" ry="10" fill="{LIQUID_CORE}" opacity="0.35" />

    <!-- Rising bubbles in the remedy -->
    <circle cx="62" cy="112" r="5" fill="{LIQUID_CORE}" opacity="0.85" />
    <circle cx="84" cy="120" r="4" fill="{LIQUID_CORE}" opacity="0.7" />
    <circle cx="74" cy="106" r="3" fill="{LIQUID_CORE}" opacity="0.8" />

    <!-- Glass highlight down the left shoulder -->
    <ellipse cx="54" cy="94" rx="6" ry="16" fill="{GLASS_LIGHT}" opacity="0.45"
             transform="rotate(-18 54 94)" />

    <!-- Flask lip ringing the neck -->
    <rect x="58" y="36" width="36" height="10" rx="4"
          fill="{GLASS_MID}" stroke="{GLASS_LIGHT}" stroke-width="3" />

    <!-- Cork stopper sealing the flask -->
    <rect x="65" y="16" width="22" height="22" rx="5"
          fill="url(#corkGrad)" stroke="{LIQUID_CORE}" stroke-width="2.5" />
    """
    return svg_wrap(w, h, defs, body)


def methane_bomb() -> str:
    w = h = SIZE
    defs = f"""
    <linearGradient id="canisterGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{ALLOY_MID}" />
      <stop offset="45%" stop-color="{ALLOY_LIGHT}" />
      <stop offset="100%" stop-color="{ALLOY_DARK}" />
    </linearGradient>
    <linearGradient id="resinGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{METHANE_DARK}" />
      <stop offset="35%" stop-color="{METHANE_BRIGHT}" />
      <stop offset="55%" stop-color="{METHANE_CORE}" />
      <stop offset="100%" stop-color="{METHANE_MID}" />
    </linearGradient>
    """
    body = f"""
    {corner_brackets(w, h, METHANE_BRIGHT, 0.9)}

    <!-- Riveted alloy canister body -->
    <rect x="44" y="46" width="64" height="84" rx="18"
          fill="url(#canisterGrad)" stroke="{ALLOY_LIGHT}" stroke-width="3.5" />

    <!-- Glowing pressurized tholin-resin vent band -->
    <rect x="44" y="74" width="64" height="24" rx="3"
          fill="url(#resinGrad)" stroke="{METHANE_CORE}" stroke-width="2.5" />
    <line x1="60" y1="74" x2="60" y2="98" stroke="{ALLOY_DARK}" stroke-width="4" />
    <line x1="92" y1="74" x2="92" y2="98" stroke="{ALLOY_DARK}" stroke-width="4" />

    <!-- End-cap rivet dots -->
    <circle cx="56" cy="58" r="3" fill="{ALLOY_DARK}" />
    <circle cx="96" cy="58" r="3" fill="{ALLOY_DARK}" />
    <circle cx="56" cy="116" r="3" fill="{ALLOY_DARK}" />
    <circle cx="96" cy="116" r="3" fill="{ALLOY_DARK}" />

    <!-- Top igniter collar -->
    <rect x="60" y="34" width="32" height="14" rx="4"
          fill="{ALLOY_MID}" stroke="{ALLOY_LIGHT}" stroke-width="3" />

    <!-- Short fuse and hot spark -->
    <path d="M76 34 C76 22 86 18 96 20"
          fill="none" stroke="{CORK_BRIGHT}" stroke-width="4.5" stroke-linecap="round" />
    <polygon points="100,10 104,18 113,17 106,23 110,31 101,26 95,32 96,23 89,18 97,18"
             fill="{METHANE_CORE}" stroke="{METHANE_BRIGHT}" stroke-width="2" />
    """
    return svg_wrap(w, h, defs, body)


def frost_bomb() -> str:
    w = h = SIZE
    defs = f"""
    <radialGradient id="orbGrad" cx="38%" cy="38%" r="65%">
      <stop offset="0%" stop-color="{MEMBRANE_LIGHT}" />
      <stop offset="55%" stop-color="{MEMBRANE_MID}" />
      <stop offset="100%" stop-color="{MEMBRANE_DARK}" />
    </radialGradient>
    <linearGradient id="shardGrad" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{FROST_CORE}" />
      <stop offset="55%" stop-color="{FROST_BRIGHT}" />
      <stop offset="100%" stop-color="{FROST_MID}" />
    </linearGradient>
    """
    body = f"""
    {corner_brackets(w, h, FROST_BRIGHT, 0.9)}

    <!-- Protruding frost crystal shards behind and around the orb -->
    <polygon points="76,18 85,48 67,48" fill="url(#shardGrad)" stroke="{FROST_CORE}" stroke-width="2" />
    <polygon points="122,56 96,74 90,58" fill="url(#shardGrad)" stroke="{FROST_CORE}" stroke-width="2" />
    <polygon points="30,56 62,58 56,74" fill="url(#shardGrad)" stroke="{FROST_CORE}" stroke-width="2" />
    <polygon points="118,116 90,106 98,92" fill="url(#shardGrad)" stroke="{FROST_CORE}" stroke-width="2" />
    <polygon points="34,116 54,92 62,106" fill="url(#shardGrad)" stroke="{FROST_CORE}" stroke-width="2" />

    <!-- Membrane-wrapped spherical cryo body -->
    <circle cx="76" cy="86" r="36"
            fill="url(#orbGrad)" stroke="{FROST_BRIGHT}" stroke-width="3.5" />

    <!-- Woven clasp straps crossing the membrane -->
    <path d="M44 76 Q76 92 108 76" fill="none" stroke="{ALLOY_LIGHT}" stroke-width="4" opacity="0.85" />
    <path d="M46 98 Q76 82 106 98" fill="none" stroke="{ALLOY_LIGHT}" stroke-width="4" opacity="0.85" />

    <!-- Glowing cryo core window in center -->
    <polygon points="76,68 90,86 76,104 62,86"
             fill="{FROST_CORE}" stroke="{FROST_MID}" stroke-width="3" />

    <!-- Top metal seal collar -->
    <rect x="64" y="42" width="24" height="10" rx="4"
          fill="{ALLOY_MID}" stroke="{FROST_BRIGHT}" stroke-width="2.5" />
    """
    return svg_wrap(w, h, defs, body)


def jaw_trap() -> str:
    w = h = SIZE
    defs = f"""
    <linearGradient id="jawGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{ALLOY_LIGHT}" />
      <stop offset="100%" stop-color="{ALLOY_MID}" />
    </linearGradient>
    <radialGradient id="plateGrad">
      <stop offset="0%" stop-color="{PHOSPHOR_CORE}" />
      <stop offset="60%" stop-color="{PHOSPHOR_BRIGHT}" />
      <stop offset="100%" stop-color="{PHOSPHOR_DARK}" />
    </radialGradient>
    """
    # Teeth along each open jaw: root position, and lean toward the middle.
    teeth = ''.join(
        f'<polygon points="{x - 7},{y} {x + 7},{y} {x + lean},{y - 30}" '
        f'fill="{CHITIN_LIGHT}" stroke="{CHITIN_DARK}" stroke-width="2" />'
        for x, y, lean in (
            (36, 76, 7),
            (56, 62, 4),
            (76, 57, 0),
            (96, 62, -4),
            (116, 76, -7),
        )
    )
    front_teeth = ''.join(
        f'<polygon points="{x - 8},{y} {x + 8},{y} {x + lean},{y - 32}" '
        f'fill="{CHITIN_LIGHT}" stroke="{CHITIN_DARK}" stroke-width="2" />'
        for x, y, lean in ((46, 116, 6), (76, 124, 0), (106, 116, -6))
    )
    body = f"""
    {corner_brackets(w, h, PHOSPHOR_BRIGHT, 0.9)}

    <!-- Far jaw, lying open behind the trigger plate -->
    {teeth}
    <path d="M24 92 A52 34 0 0 1 128 92" fill="none"
          stroke="url(#jawGrad)" stroke-width="9" stroke-linecap="round" />

    <!-- Glowing trigger plate -->
    <ellipse cx="76" cy="92" rx="25" ry="12"
             fill="url(#plateGrad)" stroke="{PHOSPHOR_CORE}" stroke-width="2.5" />

    <!-- Near jaw and its larger teeth -->
    {front_teeth}
    <path d="M24 92 A52 34 0 0 0 128 92" fill="none"
          stroke="url(#jawGrad)" stroke-width="11" stroke-linecap="round" />

    <!-- Hinge springs -->
    <circle cx="24" cy="92" r="9" fill="{ALLOY_DARK}" stroke="{ALLOY_LIGHT}" stroke-width="3.5" />
    <circle cx="128" cy="92" r="9" fill="{ALLOY_DARK}" stroke="{ALLOY_LIGHT}" stroke-width="3.5" />
    """
    return svg_wrap(w, h, defs, body)


def methane_trip_mine() -> str:
    w = h = SIZE
    defs = f"""
    <linearGradient id="shellGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{ALLOY_MID}" />
      <stop offset="45%" stop-color="{ALLOY_LIGHT}" />
      <stop offset="100%" stop-color="{ALLOY_DARK}" />
    </linearGradient>
    <linearGradient id="chargeGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{METHANE_DARK}" />
      <stop offset="35%" stop-color="{METHANE_BRIGHT}" />
      <stop offset="55%" stop-color="{METHANE_CORE}" />
      <stop offset="100%" stop-color="{METHANE_MID}" />
    </linearGradient>
    """
    body = f"""
    {corner_brackets(w, h, METHANE_BRIGHT, 0.9)}

    <!-- Trip cords strung from the igniter down to the floor pegs -->
    <path d="M76 56 Q44 74 23 94 M76 56 Q108 74 129 94"
          fill="none" stroke="{CORD_LIGHT}" stroke-width="4.5" stroke-linecap="round" />
    <polygon points="17,90 29,90 26,124 20,124" fill="{ALLOY_LIGHT}"
             stroke="{ALLOY_DARK}" stroke-width="2" />
    <polygon points="123,90 135,90 132,124 126,124" fill="{ALLOY_LIGHT}"
             stroke="{ALLOY_DARK}" stroke-width="2" />

    <!-- Squat charge: lid, glowing resin band, and skirt -->
    <polygon points="54,70 98,70 112,86 40,86"
             fill="url(#shellGrad)" stroke="{ALLOY_LIGHT}" stroke-width="3" />
    <rect x="42" y="86" width="68" height="17"
          fill="url(#chargeGrad)" stroke="{METHANE_CORE}" stroke-width="2.5" />
    <polygon points="40,103 112,103 120,124 32,124"
             fill="url(#shellGrad)" stroke="{ALLOY_LIGHT}" stroke-width="3" />

    <!-- Igniter collar and live ember -->
    <rect x="66" y="56" width="20" height="14" rx="3"
          fill="{ALLOY_MID}" stroke="{ALLOY_LIGHT}" stroke-width="3" />
    <polygon points="76,26 82,38 94,42 82,47 76,58 70,47 58,42 70,38"
             fill="{METHANE_CORE}" stroke="{METHANE_BRIGHT}" stroke-width="2.5" />
    """
    return svg_wrap(w, h, defs, body)


ICONS = [
    ('consumable_healing_potion.png', SIZE, SIZE, healing_potion),
    ('consumable_methane_bomb.png', SIZE, SIZE, methane_bomb),
    ('consumable_frost_bomb.png', SIZE, SIZE, frost_bomb),
    ('consumable_jaw_trap.png', SIZE, SIZE, jaw_trap),
    ('consumable_methane_trip_mine.png', SIZE, SIZE, methane_trip_mine),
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
