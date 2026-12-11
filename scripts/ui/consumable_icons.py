#!/usr/bin/env python3
"""Generate high-DPI consumable HUD icons into assets/ui/.

Produces a transparent PNG sprite (4x the 38px logical HUD height, 152x152):
  - consumable_healing_potion.png: a round-bottomed flask of red remedy
    with a corked neck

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
OUT_DIR = ROOT / "assets" / "ui"

SCALE = 4
SIZE = 38 * SCALE  # 152

# Shared recessed slate tone (aligned with scripts/ui/power_icons.py)
SLATE_RECESS = "#091119"

# Cork palette: warm amber (aligned with scripts/ui/ranged_icons.py)
CORK_BRIGHT = "#f5b856"
CORK_DARK = "#593610"

# Glass and remedy palette: pale cyan glass over a warm red liquid
GLASS_LIGHT = "#d9f6f8"
GLASS_MID = "#8fd4de"
LIQUID_CORE = "#ffe3d6"
LIQUID_BRIGHT = "#ff8a7a"
LIQUID_MID = "#e34a5a"
LIQUID_DARK = "#8f2333"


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


ICONS = [
    ("consumable_healing_potion.png", SIZE, SIZE, healing_potion),
]


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        for filename, width, height, builder in ICONS:
            svg_path = tmp_path / f"{filename}.svg"
            png_path = OUT_DIR / filename
            svg_path.write_text(builder(), encoding="utf-8")
            subprocess.run(
                [
                    "rsvg-convert",
                    "--width",
                    str(width),
                    "--height",
                    str(height),
                    "--output",
                    str(png_path),
                    str(svg_path),
                ],
                check=True,
            )
            print(f"Wrote {png_path.relative_to(ROOT)} ({width}x{height})")


if __name__ == "__main__":
    main()
