"""Renders the MSIX logos in Assets/ from the app icon.

Run after the icon changes: python3 packaging/msix/make-assets.py
Needs cairosvg (pip install cairosvg). Sizes of 32 pixels and less use the
simplified icon, like the Windows .ico.
"""

import io
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parent
ICONS = ROOT.parents[1] / "crates" / "hdrshot-gui" / "assets"
OUT = ROOT / "Assets"


def icon(size):
    svg = ICONS / ("icon-small.svg" if size <= 32 else "icon.svg")
    png = cairosvg.svg2png(url=str(svg), output_width=size, output_height=size)
    return Image.open(io.BytesIO(png)).convert("RGBA")


def save(name, width, height, share):
    """The icon at `share` of the height, centered on a transparent canvas."""
    canvas = Image.new("RGBA", (width, height))
    size = round(height * share)
    canvas.alpha_composite(icon(size), ((width - size) // 2, (height - size) // 2))
    canvas.save(OUT / name)


# Start menu, taskbar and Explorer. The unplated versions keep the icon's
# own background instead of the accent-colored plate.
for scale in (100, 125, 150, 200, 400):
    side = 44 * scale // 100
    save(f"Square44x44Logo.scale-{scale}.png", side, side, 1)
for size in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256):
    for form in ("", "_altform-unplated", "_altform-lightunplated"):
        save(f"Square44x44Logo.targetsize-{size}{form}.png", size, size, 1)
# Start tiles and the Store.
for scale in (100, 200):
    save(f"Square150x150Logo.scale-{scale}.png", 150 * scale // 100, 150 * scale // 100, 0.66)
    save(f"Wide310x150Logo.scale-{scale}.png", 310 * scale // 100, 150 * scale // 100, 0.66)
    save(f"StoreLogo.scale-{scale}.png", 50 * scale // 100, 50 * scale // 100, 1)
