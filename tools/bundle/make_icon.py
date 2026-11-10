# /// script
# dependencies = ["pillow"]
# ///
"""Draws zcel's placeholder app icon: a rounded square holding a sheet grid.

Run with `uv run tools/bundle/make_icon.py [out.png]`; the result is
committed as assets/icon/zcel-1024.png, which tools/bundle/macos.sh turns
into an .icns. Replace both when real artwork exists.
"""

import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter

SIZE = 1024
SCALE = 4  # draw large, then downsample, for smooth edges
S = SIZE * SCALE

TOP = (52, 120, 214)  # body gradient, top to bottom
BOTTOM = (28, 72, 160)
CARD = (250, 251, 253, 255)
HEADER = (220, 230, 245, 255)
LINE = (186, 200, 222, 255)
SELECT = (28, 72, 160, 255)


def px(v: float) -> int:
    return round(v * SCALE)


def rounded_mask(box: tuple, radius: float) -> Image.Image:
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle(tuple(px(v) for v in box), px(radius), fill=255)
    return mask


def gradient(top: tuple, bottom: tuple) -> Image.Image:
    column = Image.new("RGB", (1, S))
    for y in range(S):
        t = y / (S - 1)
        column.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
    return column.resize((S, S))


def main() -> None:
    out = sys.argv[1] if len(sys.argv) > 1 else "assets/icon/zcel-1024.png"
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # The body follows Apple's icon grid: an 824pt rounded square centred
    # on the 1024pt canvas, over a soft shadow.
    inset, radius = 100, 185
    body = (inset, inset, SIZE - inset, SIZE - inset)
    shadow = rounded_mask((body[0], body[1] + 12, body[2], body[3] + 12), radius)
    shadow = shadow.point(lambda v: v * 70 // 255).filter(ImageFilter.GaussianBlur(px(14)))
    img.paste((0, 0, 0, 255), (0, 0), shadow)
    img.paste(gradient(TOP, BOTTOM), (0, 0), rounded_mask(body, radius))

    # The sheet: a card with a header row and column, grid lines and one
    # selected cell, all drawn on a layer clipped to the card's corners.
    x0, y0, x1, y1 = 236, 262, 788, 762
    cols, rows = 3, 4
    head_w, head_h = 92, 84
    cw = (x1 - x0 - head_w) / cols
    rh = (y1 - y0 - head_h) / rows

    sheet = Image.new("RGBA", (S, S), CARD)
    d = ImageDraw.Draw(sheet)
    d.rectangle((px(x0), px(y0), px(x1), px(y0 + head_h)), fill=HEADER)
    d.rectangle((px(x0), px(y0), px(x0 + head_w), px(y1)), fill=HEADER)
    lw = px(6)
    for i in range(cols):
        x = x0 + head_w + i * cw
        d.line((px(x), px(y0), px(x), px(y1)), fill=LINE, width=lw)
    for j in range(rows):
        y = y0 + head_h + j * rh
        d.line((px(x0), px(y), px(x1), px(y)), fill=LINE, width=lw)
    sx, sy = x0 + head_w + cw, y0 + head_h + rh
    d.rectangle((px(sx), px(sy), px(sx + cw), px(sy + rh)), outline=SELECT, width=px(14))

    card = rounded_mask((x0, y0, x1, y1), 36)
    img.paste(sheet, (0, 0), ImageChops.multiply(card, sheet.getchannel("A")))

    img.resize((SIZE, SIZE), Image.LANCZOS).save(out, optimize=True)


if __name__ == "__main__":
    main()
