"""Measures the PDFs Excel makes of wordart.xlsx (make-wordart.ps1 -Pdf dir)
and writes wordart.measured.txt, which crates/zcel_io/tests/wordart.rs reads:

    python tools/oracle/windows/measure-wordart.py dir > \
        crates/zcel_io/tests/fixtures/excel-oracle/wordart.measured.txt

A block a shape, from its sheet and name on. All lengths are points of the
sheet from the top left corner of the shape:

    points  corners of the outlines Excel drew its letters by, some of them;
            on the sheets of transforms
    cells   how a square of 6 points a side looks on average, on white:
            its column, its row and its colour, for those that are not
            white. The first square begins 9 points to the left of the
            shape and 15 above it. On the other sheets

Excel prints at 60 %, and rounds the columns so that shapes come out wider
than that, but not their text. So text is measured at 60 %, from the edge of
the shape it is set from: the left, or the middle where it is centred.

Needs PyMuPDF and numpy.
"""

import re
import sys
import zipfile
from pathlib import Path

import fitz
import numpy as np

CELL = 6
FINE = 4
LEFT, TOP, COLS, ROWS = -9, -15, 51, 17
PRINTED = 0.6
CENTRED = ("gradient centred",)
ALONG = ("textArchUp", "textArchDown", "textCircle", "textButton")
TURNED = ("turned", "turned shadow")


def names(book):
    """The name, the width and the text of each sheet's shapes, in order."""
    out = {}
    with zipfile.ZipFile(book) as z:
        sheets = re.findall(r'<sheet [^>]*name="([^"]+)"', z.read("xl/workbook.xml").decode())
        for n, sheet in enumerate(sheets, 1):
            xml = z.read(f"xl/drawings/drawing{n}.xml").decode()
            out[sheet] = []
            for shape in re.findall(r"<xdr:sp .*?</xdr:sp>", xml, re.S):
                name = re.search(r'<xdr:cNvPr id="\d+" name="([^"]*)"', shape)[1]
                wide = int(re.search(r'<a:ext cx="(\d+)"', shape)[1]) / 12700
                if name != "mark":
                    out[sheet].append((name, wide, re.findall(r"<a:t>([^<]*)", shape)))
    return out


def main():
    folder = Path(sys.argv[1])
    print("# Written by tools/oracle/windows/measure-wordart.py, which says what the lines mean.")
    for sheet, shapes in names(folder / "wordart.xlsx").items():
        page = fitz.open(folder / f"{sheet}.pdf")[0]
        drawings = page.get_drawings()
        small = [d for d in drawings if d["fill"] == (0, 0, 0) and max(d["rect"].width, d["rect"].height) < 6]
        # The squares put at 2, 2 and 890, 1225.
        a, b = small[0]["rect"], small[-1]["rect"]
        sx, sy = (b.x0 - a.x0) / 888, (b.y0 - a.y0) / 1223
        ox, oy = a.x0 - 2 * sx, a.y0 - 2 * sy
        at = lambda n: (10 + 310 * (n % 3), 20 + 102 * (n // 3))
        if "ransform" in sheet:
            rest = [d for d in drawings if d not in (small[0], small[-1])]
            for n, (name, _, runs) in enumerate(shapes):
                # Excel draws the shapes in their order: letters along a
                # path one by one, others a line or a run at a time.
                if name.split()[0] in ALONG:
                    count = len("".join("".join(runs).split()))
                else:
                    count = sum(len(r.splitlines()) for r in runs) + (name in ("textWave1 long", "textInflate underlined"))
                print(f"\nshape {sheet}|{name}")
                if "styled" in name:
                    # Of what else is drawn of these no count is known. What
                    # comes after them is the last there is.
                    rest = rest[-1:]
                    continue
                mine, rest = rest[:count], rest[count:]
                ends = [i[-1] for d in mine for i in d["items"] if i[0] in "lc"]
                points = np.array([((p.x - ox) / sx, (p.y - oy) / sy) for p in ends]) - at(n)
                some = points[:: max(1, len(points) // 60)]
                print("points", " ".join(f"{v:.1f}" for v in some.ravel()))
            assert not rest, sheet
            continue
        shot = page.get_pixmap(matrix=fitz.Matrix(FINE / PRINTED, FINE / PRINTED), alpha=False)
        pixels = np.frombuffer(shot.samples, np.uint8).reshape(shot.h, shot.w, 3).astype(float)
        for n, (name, wide, _) in enumerate(shapes):
            print(f"\nshape {sheet}|{name}")
            fixed = wide / 2 if name in CENTRED + TURNED else 0
            x = ((at(n)[0] + fixed) * sx + ox) / PRINTED - fixed
            y = (at(n)[1] * sy + oy) / PRINTED
            if name in TURNED:
                # The edge the text begins at goes round the middle.
                wider = fixed * (sx / PRINTED - 1)
                x -= wider * np.cos(np.radians(15))
                y -= wider * np.sin(np.radians(15))
            x, y = round((x + LEFT) * FINE), round((y + TOP) * FINE)
            step = CELL * FINE
            cells = []
            for row in range(ROWS):
                for col in range(COLS):
                    if n == 0 and row < 2 and col < 2:
                        # The square the page is measured by.
                        continue
                    part = pixels[y + row * step :, x + col * step :][:step, :step]
                    color = part.reshape(-1, 3).mean(0).round().astype(int)
                    if part.size and (color < 252).any():
                        cells.append("{},{},{:02x}{:02x}{:02x}".format(col, row, *color))
            print("cells", " ".join(cells))


main()
