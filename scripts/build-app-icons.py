"""Build Mandar's Tauri icons on macOS with Python 3 and Pillow."""

import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
ICONS = ROOT / 'src-tauri/icons'
LOGO = ROOT / 'src/assets/logo/mandar-logo@1x.png'
VECTOR_LOGO = ROOT / 'src/assets/logo/mandar-logo.svg'


def graphite_tile(size: int) -> Image.Image:
    side = size * 440 // 512
    # Sample the original macOS tile's continuous corner at 512px and reflect it.
    corner = [(108, 0), (93, 1), (80, 4), (69, 8), (54, 16), (42, 24), (33, 32)]
    corner += [(y, x) for x, y in reversed(corner)]
    points = []
    for _ in range(4):
        points.extend((round(x * side / 110), round(y * side / 110)) for x, y in corner)
        corner = [(y, 440 - x) for x, y in corner]
    mask = Image.new('L', (side * 4, side * 4))
    ImageDraw.Draw(mask).polygon(points, fill=255)
    mask = mask.resize((side, side), Image.Resampling.BOX)
    top, bottom = (48, 45, 47), (33, 31, 33)
    tile = Image.new('RGB', (1, side))
    for y in range(side):
        color = tuple(round(a + (b - a) * y / (side - 1)) for a, b in zip(top, bottom))
        tile.putpixel((0, y), color)
    tile = tile.resize((side, side))
    inset = Image.new('L', tile.size)
    inset.paste(mask, (0, 1))
    rim = ImageChops.subtract(mask, inset).point(lambda value: round(value * 0.08))
    tile.paste('white', (0, 0, side, side), rim)
    tile.putalpha(mask)
    canvas = Image.new('RGBA', (size, size))
    canvas.paste(tile, ((size - side) // 2,) * 2)
    return canvas


def app_icon(logo: Image.Image, size: int) -> Image.Image:
    if size <= 64:
        return logo.resize((size, size), Image.Resampling.NEAREST)
    canvas = graphite_tile(size)
    side = 32 * (3 * size // 128)
    sprite = logo.resize((side, side), Image.Resampling.NEAREST)
    canvas.alpha_composite(sprite, ((size - side) // 2,) * 2)
    return canvas


def main() -> None:
    logo = Image.open(LOGO).convert('RGBA')
    if logo.size != (32, 32):
        raise ValueError('Expected a native 32x32 logo')
    icons = {size: app_icon(logo, size) for size in (16, 32, 64, 128, 256, 512, 1024)}
    with TemporaryDirectory() as temp:
        iconset = Path(temp) / 'Mandar.iconset'
        iconset.mkdir()
        for size in (16, 32, 128, 256, 512):
            icons[size].save(iconset / f'icon_{size}x{size}.png')
            icons[size * 2].save(iconset / f'icon_{size}x{size}@2x.png')
        subprocess.run(['iconutil', '-c', 'icns', iconset, '-o', ICONS / 'icon.icns'], check=True)
    icons[32].save(ICONS / '32x32.png')
    icons[128].save(ICONS / '128x128.png')
    icons[256].save(ICONS / '128x128@2x.png')
    icons[512].save(ICONS / 'icon.png')
    # macOS 26 and later put any other icon format on a light plate.
    shutil.copy(VECTOR_LOGO, ICONS / 'Mandar.icon/Assets')


if __name__ == '__main__':
    main()
