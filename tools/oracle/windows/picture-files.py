"""Makes the images make-pictures.ps1 puts in its workbooks, in the folder
given: photo.png and photo.jpg (four coloured quarters, each darker to its
left), ramp.png (greys, reds, greens and blues from dark to light) and
tile.png (for a sheet's background). They are made here, so that they are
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

tile = Image.new("RGB", (32, 24), (235, 240, 250))
for at in range(24):
    tile.putpixel((at, at), (120, 150, 200))
tile.save(out + "/tile.png", dpi=(96, 96))
