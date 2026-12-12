#!/usr/bin/env python3
"""Draws assets/shadows/*.png: a blurred rounded rectangle per shadow level.

The interface stretches them as nine-patches (qml/controls/Shadow.qml), so a shadow costs one
textured rectangle and needs no shader effect. Needs Pillow. Keep LEVELS in step with Shadow.qml.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

# name: (extent around the shape, corner radius); the blur ends within the extent
LEVELS = {"small": (6, 10), "card": (18, 14), "floating": (32, 16)}
OVERSAMPLE = 4

out = Path(__file__).resolve().parent.parent / "assets" / "shadows"
out.mkdir(parents=True, exist_ok=True)
for name, (extent, radius) in LEVELS.items():
    size = 2 * (extent + radius) + 4
    k = OVERSAMPLE
    mask = Image.new("L", (size * k, size * k), 0)
    box = [extent * k, extent * k, (size - extent) * k - 1, (size - extent) * k - 1]
    ImageDraw.Draw(mask).rounded_rectangle(box, radius * k, fill=255)
    mask = mask.filter(ImageFilter.GaussianBlur(extent * k / 2.8)).resize((size, size), Image.LANCZOS)
    image = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    image.putalpha(mask)
    image.save(out / f"{name}.png", optimize=True)
    print(name, size, "edge alpha", mask.getpixel((0, size // 2)))
