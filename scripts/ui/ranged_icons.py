#!/usr/bin/env python3
"""Generate high-DPI abstract ranged-weapon HUD state icons into assets/ui/.

Produces six transparent PNG sprites (4x the 38px logical HUD height):
  - One-handed (152x152, displayed at 38x38): loaded, empty, reloading
  - Two-handed (328x152, displayed at 82x38): loaded, empty, reloading

The visual language is weapon-agnostic (faceted Plutonian chamber / breech
geometry) so future one-handed and two-handed ranged weapons fit naturally.
Requires `rsvg-convert` on PATH.
"""

import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = ROOT / 'assets' / 'ui'

SCALE = 4
ONE_HAND_W = 38 * SCALE  # 152
TWO_HAND_W = 82 * SCALE  # 328
HEIGHT = 38 * SCALE  # 152

# Palette aligned with docs/design/art-style.md and crates/plutonian-ui/src/ui.rs
CYAN_CORE = '#d4fbff'
CYAN_BRIGHT = '#72edf8'
CYAN_MID = '#2fb8d4'
CYAN_DARK = '#175e73'
CYAN_GLOW = '#5ce6f5'

SLATE_LINE = '#587082'
SLATE_DIM = '#384b59'
SLATE_RECESS = '#091119'
SLATE_RECESS_ALT = '#0f1c28'

EMPTY_ACCENT = '#cf6a6a'
EMPTY_MUTED = '#7d4045'
EMPTY_DARK = '#241318'

AMBER_CORE = '#ffe39e'
AMBER_BRIGHT = '#f5b856'
AMBER_MID = '#c98229'
AMBER_DARK = '#593610'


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


def one_hand_loaded() -> str:
    w, h = ONE_HAND_W, HEIGHT
    cx, cy = w // 2, h // 2
    defs = f"""
    <radialGradient id="cyanBloom" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{CYAN_GLOW}" stop-opacity="0.55" />
      <stop offset="55%" stop-color="{CYAN_MID}" stop-opacity="0.18" />
      <stop offset="100%" stop-color="{CYAN_MID}" stop-opacity="0.0" />
    </radialGradient>
    <linearGradient id="coreGrad" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{CYAN_CORE}" />
      <stop offset="50%" stop-color="{CYAN_BRIGHT}" />
      <stop offset="100%" stop-color="{CYAN_MID}" />
    </linearGradient>
    """
    body = f"""
    <!-- Soft cyan bloom behind charged chamber -->
    <circle cx="{cx}" cy="{cy}" r="60" fill="url(#cyanBloom)" />

    {corner_brackets(w, h, CYAN_MID, 0.9)}

    <!-- Faceted octagonal breech ring -->
    <polygon points="56,28 96,28 124,56 124,96 96,124 56,124 28,96 28,56"
             fill="{SLATE_RECESS}" fill-opacity="0.72"
             stroke="{CYAN_BRIGHT}" stroke-width="6" stroke-linejoin="miter" />

    <!-- Four locking sight ticks (N/S/E/W) -->
    <g stroke="{CYAN_CORE}" stroke-width="6" stroke-linecap="butt">
      <line x1="{cx}" y1="14" x2="{cx}" y2="30" />
      <line x1="{cx}" y1="122" x2="{cx}" y2="138" />
      <line x1="14" y1="{cy}" x2="30" y2="{cy}" />
      <line x1="122" y1="{cy}" x2="138" y2="{cy}" />
    </g>

    <!-- Charged faceted crystal/bolt core -->
    <polygon points="{cx},42 110,{cy} {cx},110 42,{cy}"
             fill="url(#coreGrad)" stroke="{CYAN_CORE}" stroke-width="3" stroke-linejoin="miter" />
    <!-- Upper-left facet highlight + lower-right facet shadow -->
    <polygon points="{cx},42 110,{cy} {cx},{cy}" fill="{CYAN_CORE}" opacity="0.55" />
    <polygon points="{cx},{cy} 110,{cy} {cx},110" fill="{CYAN_DARK}" opacity="0.45" />
    <polygon points="{cx},58 94,{cy} {cx},94 58,{cy}" fill="{CYAN_CORE}" opacity="0.95" />
    """
    return svg_wrap(w, h, defs, body)


def one_hand_empty() -> str:
    w, h = ONE_HAND_W, HEIGHT
    cx, cy = w // 2, h // 2
    body = f"""
    {corner_brackets(w, h, SLATE_DIM, 0.7)}

    <!-- Hollow recessed octagonal chamber (broken on diagonal to signal uncharged/open) -->
    <polygon points="56,28 96,28 124,56 124,96 96,124 56,124 28,96 28,56"
             fill="{SLATE_RECESS}" fill-opacity="0.65"
             stroke="{SLATE_LINE}" stroke-width="5" stroke-dasharray="22 10" />

    <!-- Recessed hollow core outline -->
    <polygon points="{cx},46 106,{cy} {cx},106 46,{cy}"
             fill="{EMPTY_DARK}" fill-opacity="0.7"
             stroke="{EMPTY_MUTED}" stroke-width="5" stroke-linejoin="miter" />

    <!-- Crisp muted-coral empty slash across the hollow chamber -->
    <line x1="48" y1="104" x2="104" y2="48"
          stroke="{EMPTY_ACCENT}" stroke-width="7" stroke-linecap="square" />
    """
    return svg_wrap(w, h, '', body)


def one_hand_reloading() -> str:
    w, h = ONE_HAND_W, HEIGHT
    cx, cy = w // 2, h // 2
    defs = f"""
    <radialGradient id="amberBloom" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{AMBER_BRIGHT}" stop-opacity="0.35" />
      <stop offset="100%" stop-color="{AMBER_MID}" stop-opacity="0.0" />
    </radialGradient>
    """
    body = f"""
    <circle cx="{cx}" cy="{cy}" r="58" fill="url(#amberBloom)" />

    {corner_brackets(w, h, AMBER_MID, 0.9)}

    <!-- Amber octagonal breech housing (open interior so the live progress fill glows through) -->
    <polygon points="56,28 96,28 124,56 124,96 96,124 56,124 28,96 28,56"
             fill="{SLATE_RECESS}" fill-opacity="0.18"
             stroke="{AMBER_BRIGHT}" stroke-width="5.5" />

    <!-- Twin faceted feed chevrons driving left-to-right (matching progress fill direction) -->
    <g fill="none" stroke-linejoin="miter" stroke-linecap="square">
      <polyline points="44,50 72,{cy} 44,102"
                stroke="{AMBER_MID}" stroke-width="9" />
      <polyline points="44,50 72,{cy} 44,102"
                stroke="{AMBER_BRIGHT}" stroke-width="4" />
      <polyline points="74,46 106,{cy} 74,106"
                stroke="{AMBER_BRIGHT}" stroke-width="10" />
      <polyline points="74,46 106,{cy} 74,106"
                stroke="{AMBER_CORE}" stroke-width="4.5" />
    </g>
    """
    return svg_wrap(w, h, defs, body)


def two_hand_loaded() -> str:
    w, h = TWO_HAND_W, HEIGHT
    cy = h // 2
    defs = f"""
    <radialGradient id="cyanBloom2h" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{CYAN_GLOW}" stop-opacity="0.52" />
      <stop offset="60%" stop-color="{CYAN_MID}" stop-opacity="0.18" />
      <stop offset="100%" stop-color="{CYAN_MID}" stop-opacity="0.0" />
    </radialGradient>
    <linearGradient id="boltGrad" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="{CYAN_CORE}" />
      <stop offset="48%" stop-color="{CYAN_BRIGHT}" />
      <stop offset="100%" stop-color="{CYAN_MID}" />
    </linearGradient>
    """
    body = f"""
    <!-- Soft cyan bloom along the breech -->
    <ellipse cx="{w // 2}" cy="{cy}" rx="132" ry="52" fill="url(#cyanBloom2h)" />

    {corner_brackets(w, h, CYAN_MID, 0.9)}

    <!-- Elongated faceted two-handed breech frame -->
    <polygon points="48,30 280,30 302,54 302,98 280,122 48,122 26,98 26,54"
             fill="{SLATE_RECESS}" fill-opacity="0.72"
             stroke="{CYAN_BRIGHT}" stroke-width="6" stroke-linejoin="miter" />

    <!-- Twin locking lugs top & bottom -->
    <g stroke="{CYAN_CORE}" stroke-width="6" stroke-linecap="butt">
      <line x1="112" y1="15" x2="112" y2="31" />
      <line x1="216" y1="15" x2="216" y2="31" />
      <line x1="112" y1="121" x2="112" y2="137" />
      <line x1="216" y1="121" x2="216" y2="137" />
      <line x1="14" y1="{cy}" x2="28" y2="{cy}" />
      <line x1="300" y1="{cy}" x2="314" y2="{cy}" />
    </g>

    <!-- Heavy charged faceted lance/bolt core spanning the chamber -->
    <polygon points="48,{cy} 72,50 256,50 280,{cy} 256,102 72,102"
             fill="url(#boltGrad)" stroke="{CYAN_CORE}" stroke-width="3" stroke-linejoin="miter" />
    <!-- Faceted top highlight & bottom shade -->
    <polygon points="48,{cy} 72,50 256,50 280,{cy}" fill="{CYAN_CORE}" opacity="0.48" />
    <polygon points="48,{cy} 280,{cy} 256,102 72,102" fill="{CYAN_DARK}" opacity="0.35" />
    <!-- Bright inner spine -->
    <polygon points="74,{cy} 88,66 240,66 254,{cy} 240,86 88,86" fill="{CYAN_CORE}" opacity="0.95" />
    """
    return svg_wrap(w, h, defs, body)


def two_hand_empty() -> str:
    w, h = TWO_HAND_W, HEIGHT
    cy = h // 2
    body = f"""
    {corner_brackets(w, h, SLATE_DIM, 0.7)}

    <!-- Elongated hollow breech frame (dashed open state) -->
    <polygon points="48,30 280,30 302,54 302,98 280,122 48,122 26,98 26,54"
             fill="{SLATE_RECESS}" fill-opacity="0.65"
             stroke="{SLATE_LINE}" stroke-width="5" stroke-dasharray="28 12" />

    <!-- Empty recessed chamber trough -->
    <polygon points="56,{cy} 76,54 252,54 272,{cy} 252,98 76,98"
             fill="{EMPTY_DARK}" fill-opacity="0.72"
             stroke="{EMPTY_MUTED}" stroke-width="5" stroke-linejoin="miter" />

    <!-- Muted-coral diagonal empty slash across center -->
    <line x1="126" y1="108" x2="202" y2="44"
          stroke="{EMPTY_ACCENT}" stroke-width="7.5" stroke-linecap="square" />
    """
    return svg_wrap(w, h, '', body)


def two_hand_reloading() -> str:
    w, h = TWO_HAND_W, HEIGHT
    cy = h // 2
    defs = f"""
    <radialGradient id="amberBloom2h" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{AMBER_BRIGHT}" stop-opacity="0.34" />
      <stop offset="100%" stop-color="{AMBER_MID}" stop-opacity="0.0" />
    </radialGradient>
    """
    body = f"""
    <ellipse cx="{w // 2}" cy="{cy}" rx="126" ry="50" fill="url(#amberBloom2h)" />

    {corner_brackets(w, h, AMBER_MID, 0.9)}

    <!-- Amber elongated breech frame (open interior so the live progress fill glows through) -->
    <polygon points="48,30 280,30 302,54 302,98 280,122 48,122 26,98 26,54"
             fill="{SLATE_RECESS}" fill-opacity="0.18"
             stroke="{AMBER_BRIGHT}" stroke-width="5.5" />

    <!-- Three inline faceted feed chevrons driving left-to-right across the breech -->
    <g fill="none" stroke-linejoin="miter" stroke-linecap="square">
      <polyline points="86,52 118,{cy} 86,100"
                stroke="{AMBER_MID}" stroke-width="9" />
      <polyline points="86,52 118,{cy} 86,100"
                stroke="{AMBER_BRIGHT}" stroke-width="4" />

      <polyline points="146,48 182,{cy} 146,104"
                stroke="{AMBER_BRIGHT}" stroke-width="10" />
      <polyline points="146,48 182,{cy} 146,104"
                stroke="{AMBER_CORE}" stroke-width="4.5" />

      <polyline points="208,46 246,{cy} 208,106"
                stroke="{AMBER_BRIGHT}" stroke-width="10" />
      <polyline points="208,46 246,{cy} 208,106"
                stroke="{AMBER_CORE}" stroke-width="4.5" />
    </g>
    """
    return svg_wrap(w, h, defs, body)


ICONS = [
    ('ranged_1h_loaded.png', ONE_HAND_W, HEIGHT, one_hand_loaded),
    ('ranged_1h_empty.png', ONE_HAND_W, HEIGHT, one_hand_empty),
    ('ranged_1h_reloading.png', ONE_HAND_W, HEIGHT, one_hand_reloading),
    ('ranged_2h_loaded.png', TWO_HAND_W, HEIGHT, two_hand_loaded),
    ('ranged_2h_empty.png', TWO_HAND_W, HEIGHT, two_hand_empty),
    ('ranged_2h_reloading.png', TWO_HAND_W, HEIGHT, two_hand_reloading),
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
