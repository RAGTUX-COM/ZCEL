#!/usr/bin/env python3
"""Measures the shapes in the PDFs Excel made of shapes.xlsx.

    pwsh tools/oracle/windows/make-shapes.ps1 -Pdf dir
    python tools/oracle/windows/measure-shapes.py dir > \
        crates/zcel_io/tests/fixtures/excel-oracle/shapes.measured.txt

Needs PyMuPDF. What it writes are numbers only, in points of the shape as it
is on the sheet, from its top-left corner:

    shape NAME W H       an AutoShape of the Presets sheets
    fill|line|both X Y X Y..  points along one path of it Excel filled, drew the
                         line of, or both
    text N W X Y WORDS   a line of the N-th text box of the Text sheet, W wide
                         as it is printed: where it starts, and its baseline
"""

import pathlib
import re
import sys
import zipfile

import fitz

HERE = pathlib.Path(__file__).parent
BOOK = HERE / "../../../crates/zcel_io/tests/fixtures/excel-oracle/shapes.xlsx"
POINTS = 18


# Excel gives these no filling.
OPEN = "arc bracketPair bracePair leftBracket rightBracket leftBrace rightBrace line lineInv".split()


def listed(sheet):
    """The names of a sheet's shapes, whether each is filled, its left and size."""
    with zipfile.ZipFile(BOOK) as book:
        xml = book.read(f"xl/drawings/drawing{sheet}.xml").decode()
    found = re.findall(r'<xdr:cNvPr id="\d+" name="([^"]*)".*?<a:off x="(\d+)".*?cx="(\d+)" cy="(\d+)".*?prst="(\w+)"', xml, re.S)
    return [
        (name, preset not in OPEN, *(int(v) / 12700 for v in box)) for name, *box, preset in found
    ]


def flat(items):
    """The runs of points a path goes through."""
    runs = []

    def go(a, b):
        if not runs or abs(runs[-1][-1] - a) > 0.01:
            runs.append([a])
        runs[-1].append(b)

    for item in items:
        if item[0] == "l":
            go(item[1], item[2])
        elif item[0] == "c":
            p0, p1, p2, p3 = item[1:]
            last = p0
            for i in range(1, 9):
                t = i / 8
                u = 1 - t
                p = p0 * u**3 + p1 * 3 * u * u * t + p2 * 3 * u * t * t + p3 * t**3
                go(last, p)
                last = p
        elif item[0] == "re":
            r = item[1]
            for a, b in ((r.tl, r.tr), (r.tr, r.br), (r.br, r.bl), (r.bl, r.tl)):
                go(a, b)
        elif item[0] == "qu":
            q = item[1]
            for a, b in ((q.ul, q.ur), (q.ur, q.lr), (q.lr, q.ll), (q.ll, q.ul)):
                go(a, b)
    return runs


def spread(runs):
    """Points at even steps along the runs."""
    lengths = [abs(b - a) for run in runs for a, b in zip(run, run[1:])]
    step = sum(lengths) / POINTS or 1
    out, due = [], 0.0
    for run in runs:
        for a, b in zip(run, run[1:]):
            length = abs(b - a)
            at = due
            while at < length:
                out.append(a + (b - a) * (at / length))
                at += step
            due = at - length
    return out


def presets(folder):
    for sheet in (1, 2, 3):
        page = fitz.open(folder / f"Presets {sheet}.pdf")[0]
        drawn = [d for d in page.get_drawings() if d["type"] in ("f", "s", "fs")]
        known = listed(sheet)
        shapes = []
        for i, (_, filled, *_) in enumerate(known):
            # Excel fills all of a shape and then draws its lines, which end
            # where the next is filled, or where one with no filling is.
            paths = [drawn.pop(0)]
            while filled and drawn and "s" not in paths[-1]["type"] and "f" in drawn[0]["type"]:
                paths.append(drawn.pop(0))
            while drawn and drawn[0]["type"] == "s":
                r = drawn[0]["rect"]
                at = ((r.x0 + r.x1) / 2 - 60) / 78.8, ((r.y0 + r.y1) / 2 - 42) / 54.3
                if i + 1 < len(known) and not known[i + 1][1]:
                    if abs(at[0] - (i + 1) % 6) < 0.6 and abs(at[1] - (i + 1) // 6) < 0.4:
                        break
                paths.append(drawn.pop(0))
            shapes.append(paths)
        if drawn:
            sys.exit(f"Presets {sheet}: {len(drawn)} paths left over")
        boxes = [fitz.Rect(s[0]["rect"]) for s in shapes]
        # The first shape is as wide as its box, as are those that end the
        # first row (the last but one, on the third sheet) and start others.
        first = boxes[0]
        across = (boxes[5].x0 - first.x0) / 5
        row = {1: 10, 2: 10, 3: 1}[sheet]
        down = (boxes[row * 6].y0 - first.y0) / row
        sx, sy = first.width / 100, first.height / 60
        for i, ((name, _, left, w, h), paths) in enumerate(zip(known, shapes)):
            x, y = first.x0 + across * (left - 20) / 130, first.y0 + down * (i // 6)
            print("shape", name, f"{w:.0f} {h:.0f}")
            for d in paths:
                points = spread(flat(d["items"]))
                at = (f"{(p.x - x) / sx:.1f} {(p.y - y) / sy:.1f}" for p in points)
                print({"f": "fill", "s": "line", "fs": "both"}[d["type"]], *at)


def texts(folder):
    page = fitz.open(folder / "Text.pdf")[0]
    boxes = [d["rect"] for d in page.get_drawings() if d["rect"].width > 60]
    # A shape with a filling and a line is there twice.
    boxes = [b for i, b in enumerate(boxes) if not any(abs(b.tl - o.tl) < 2 for o in boxes[:i])]
    for block in page.get_text("dict")["blocks"]:
        for line in block.get("lines", []):
            words = "".join(s["text"] for s in line["spans"]).strip()
            x, y = next(s for s in line["spans"] if s["text"].strip())["origin"]
            for n, box in enumerate(boxes[:24]):
                if box.x0 - 1 <= x <= box.x1 and box.y0 <= y <= box.y1 and line["dir"] == (1, 0):
                    if words and words.isascii():
                        print(f"text {n} {box.width / 0.6:.1f} {(x - box.x0) / 0.6:.1f} {(y - box.y0) / 0.6:.1f} {words}")


folder = pathlib.Path(sys.argv[1])
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
print("# What Excel drew of shapes.xlsx, measured by tools/oracle/windows/measure-shapes.py,")
print("# which says what the lines mean.")
presets(folder)
texts(folder)
