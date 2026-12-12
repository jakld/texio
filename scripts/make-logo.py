#!/usr/bin/env python3
"""Renders assets/logo/texio-icon-light.svg to the PNG sizes and the Windows icon next to it.

Run it after changing the SVG. Needs PyQt6 (with QtSvg), Pillow and ImageMagick.
"""

import io
import subprocess
from pathlib import Path

from PIL import Image
from PyQt6.QtCore import QBuffer, QIODevice, Qt
from PyQt6.QtGui import QImage, QPainter
from PyQt6.QtSvg import QSvgRenderer

LOGO = Path(__file__).resolve().parent.parent / "assets" / "logo"
SIZES = [16, 32, 48, 64, 128, 256, 512]
ICO_SIZES = [s for s in SIZES if s <= 256]


def render(svg: QSvgRenderer, size: int) -> Image.Image:
    # drawn larger and scaled down: cleaner edges at the small sizes
    scale = max(1, 1024 // size)
    image = QImage(size * scale, size * scale, QImage.Format.Format_ARGB32_Premultiplied)
    image.fill(Qt.GlobalColor.transparent)
    painter = QPainter(image)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing)
    svg.render(painter)
    painter.end()
    buffer = QBuffer()
    buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    image.save(buffer, "PNG")
    big = Image.open(io.BytesIO(buffer.data().data())).convert("RGBA")
    return big.reduce(scale) if scale > 1 else big


def main() -> None:
    svg = QSvgRenderer(str(LOGO / "texio-icon-light.svg"))
    assert svg.isValid()
    images = {size: render(svg, size) for size in SIZES}
    for size, image in images.items():
        image.save(LOGO / f"texio-{size}.png", optimize=True)
    # ImageMagick stores 256 as PNG and the small ones as bitmaps, which every Windows can read
    small = [str(LOGO / f"texio-{s}.png") for s in ICO_SIZES]
    subprocess.run(["convert", *small, str(LOGO / "texio.ico")], check=True)


if __name__ == "__main__":
    main()
