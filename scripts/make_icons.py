"""Generate Harmonia app icons (pure Pillow, no external assets).

Run from the repo root:  python scripts/make_icons.py
Outputs: assets/brand/app-icon-1024.png and the iOS AppIcon set.
"""
from __future__ import annotations

import json
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
BRAND = ROOT / "assets" / "brand"
IOS_APPICON = (
    ROOT / "apps" / "ios" / "Harmonia" / "Resources" / "Assets.xcassets" / "AppIcon.appiconset"
)

ABYSS_TOP = (6, 20, 27)
ABYSS_BOTTOM = (12, 39, 52)
LANTERN = (243, 201, 105)
SHELL = (244, 237, 223)
TIDAL = (98, 224, 207)
CORAL = (255, 126, 107)


def lerp(a: int, b: int, t: float) -> int:
    return int(round(a + (b - a) * t))


def render(size: int = 2048) -> Image.Image:
    """Render at 2x and downsample for clean edges."""
    img = Image.new("RGB", (size, size), ABYSS_TOP)
    px = img.load()
    c = size / 2
    for y in range(size):
        t = y / (size - 1)
        # Ease the vertical fade so the bottom stays deep and calm.
        base = (lerp(ABYSS_TOP[0], ABYSS_BOTTOM[0], t), lerp(ABYSS_TOP[1], ABYSS_BOTTOM[1], t), lerp(ABYSS_TOP[2], ABYSS_BOTTOM[2], t))
        for x in range(size):
            dx = (x - c) / size
            dy = (y - c * 1.08) / size
            glow = max(0.0, 1.0 - math.sqrt(dx * dx + dy * dy) * 2.05) ** 2.4
            px[x, y] = (
                min(255, int(base[0] + glow * 58)),
                min(255, int(base[1] + glow * 44)),
                min(255, int(base[2] + glow * 22)),
            )

    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)

    # Outer lantern tuner ring.
    r_out = size * 0.305
    w_out = int(size * 0.028)
    bbox = [c - r_out, c - r_out, c + r_out, c + r_out]
    d.ellipse(bbox, outline=LANTERN + (255,), width=w_out)

    # Inner quiet hairline.
    r_in = size * 0.255
    w_in = max(2, int(size * 0.006))
    d.ellipse([c - r_in, c - r_in, c + r_in, c + r_in], outline=SHELL + (70,), width=w_in)

    # Three spectral ribbons, clipped to the inner disc.
    ribbons = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    rd = ImageDraw.Draw(ribbons)
    specs = [
        (-size * 0.070, size * 0.026, 0.0, TIDAL + (255,)),
        (0.0, size * 0.032, 1.7, SHELL + (255,)),
        (size * 0.070, size * 0.024, 3.4, CORAL + (255,)),
    ]
    x0 = int(c - r_in - 10)
    x1 = int(c + r_in + 10)
    for offset, amp, phase, colour in specs:
        pts = []
        for x in range(x0, x1, 6):
            u = (x - c) / (size * 0.070)
            y = c + offset + amp * math.sin(u + phase) + amp * 0.32 * math.sin(u * 2.6 - phase * 0.7)
            pts.append((x, y))
        rd.line(pts, fill=colour, width=int(size * 0.019), joint="curve")
        # Round the caps.
        cap = int(size * 0.0095)
        for (cx, cy) in (pts[0], pts[-1]):
            rd.ellipse([cx - cap, cy - cap, cx + cap, cy + cap], fill=colour)

    mask = Image.new("L", (size, size), 0)
    md = ImageDraw.Draw(mask)
    md.ellipse([c - r_in, c - r_in, c + r_in, c + r_in], fill=255)
    clipped = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    clipped.paste(ribbons, (0, 0), mask)

    # Soft glow behind the ring and ribbons.
    glow_layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow_layer)
    gd.ellipse([c - r_out, c - r_out, c + r_out, c + r_out], outline=LANTERN + (120,), width=int(size * 0.055))
    glow_layer = glow_layer.filter(ImageFilter.GaussianBlur(size * 0.03))

    img = img.convert("RGBA")
    img.alpha_composite(glow_layer)
    img.alpha_composite(clipped)
    img.alpha_composite(layer)
    return img.resize((1024, 1024), Image.LANCZOS).convert("RGB")


def main() -> None:
    BRAND.mkdir(parents=True, exist_ok=True)
    IOS_APPICON.mkdir(parents=True, exist_ok=True)
    icon = render()
    icon.save(BRAND / "app-icon-1024.png", optimize=True)

    ios_specs = [
        ("iphone", "20x20", "2x", 40), ("iphone", "20x20", "3x", 60),
        ("iphone", "29x29", "2x", 58), ("iphone", "29x29", "3x", 87),
        ("iphone", "40x40", "2x", 80), ("iphone", "40x40", "3x", 120),
        ("iphone", "60x60", "2x", 120), ("iphone", "60x60", "3x", 180),
        ("ios-marketing", "1024x1024", "1x", 1024),
    ]
    images = []
    for idiom, size, scale, px in ios_specs:
        name = f"AppIcon-{px}.png"
        icon.resize((px, px), Image.LANCZOS).save(IOS_APPICON / name, optimize=True)
        images.append({"idiom": idiom, "size": size, "scale": scale, "filename": name})
    (IOS_APPICON / "Contents.json").write_text(
        json.dumps({"images": images, "info": {"author": "xcode", "version": 1}}, indent=2),
        encoding="utf-8",
    )
    print(f"wrote {BRAND / 'app-icon-1024.png'} and {len(ios_specs)} iOS icon files")


if __name__ == "__main__":
    main()
