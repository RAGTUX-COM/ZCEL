"""Makes the images make-pictures.ps1 puts in its workbooks, in the folder
given: photo.png and photo.jpg (four coloured quarters, each darker to its
left), ramp.png (greys, reds, greens and blues from dark to light),
tile.png (for a sheet's background), and scene.png and scene.jpg (soft
grounds, discs, lines and a rough patch, for what is made of an image). They are made here, so that they are
nobody else's.

    python tools/oracle/windows/picture-files.py folder
"""

import sys

from PIL import Image

out = sys.argv[1]

QUARTERS = [(220, 60, 50), (60, 160, 80), (50, 90, 200), (240, 200, 60)]
photo = Image.new("RGB", (240, 160))
for y in range(160):
    for x in range(240):
        color = QUARTERS[(x >= 120) + 2 * (y >= 80)]
        light = 0.6 + 0.4 * ((x % 120) / 120)
        photo.putpixel((x, y), tuple(int(v * light) for v in color))
photo.save(out + "/photo.png", dpi=(96, 96))
photo.save(out + "/photo.jpg", quality=92, dpi=(144, 144))

ramp = Image.new("RGB", (256, 64))
for y in range(64):
    for x in range(256):
        ramp.putpixel((x, y), [(x, x, x), (x, 0, 0), (0, x, 0), (0, 0, x)][y // 16])
ramp.save(out + "/ramp.png", dpi=(96, 96))

scene = Image.new("RGB", (160, 120))
DISCS = [(40, 38, 20, (230, 180, 40)), (108, 34, 24, (40, 120, 60)), (82, 88, 22, (200, 60, 60))]
rough = 7
for y in range(120):
    for x in range(160):
        color = (60 + 150 * x // 160, 80 + 100 * y // 120, 200 - 120 * x // 160)
        for cx, cy, r, disc in DISCS:
            if (x - cx) ** 2 + (y - cy) ** 2 < r * r:
                color = tuple(v * (100 + cx - x) // 100 for v in disc)
        if x > 124 and y > 60 and x % 6 < 2:
            color = (250, 250, 250) if y < 90 else (10, 10, 10)
        if x < 48 and y > 76:
            rough = (rough * 1103515245 + 12345) % 2**31
            color = tuple(v + rough // 65536 % 41 - 20 for v in color)
        scene.putpixel((x, y), tuple(max(0, min(255, v)) for v in color))
scene.save(out + "/scene.png", dpi=(96, 96))
scene.save(out + "/scene.jpg", quality=90, dpi=(96, 96))

tile = Image.new("RGB", (32, 24), (235, 240, 250))
for at in range(24):
    tile.putpixel((at, at), (120, 150, 200))
tile.save(out + "/tile.png", dpi=(96, 96))
