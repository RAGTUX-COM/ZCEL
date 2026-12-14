"""Writes the folding tables of docs/design-ribbon.md from fold2.ps1's sweeps."""
import sys, os, re

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fold2sum import blocks, form, SCALE

sys.stdout.reconfigure(encoding="utf-8")


def parts(f):
    if f == "F":
        return None
    m = re.match(r"L(\d+)S(\d+) s(\d+)((?: g\d+)*)", f)
    gal = [int(x) for x in re.findall(r"g(\d+)", m.group(4))]
    return int(m.group(1)), int(m.group(2)), int(m.group(3)), gal


def describe(pf, f, pw, w):
    if f == "F":
        return "folds into one button"
    a, b = parts(pf), parts(f)
    if a[3] and b[3]:
        return f"gallery narrows ({a[3][0]} to {b[3][0]} px)"
    if a[3] and not b[3]:
        return "gallery becomes a large dropdown" if b[0] > a[0] else "gallery becomes a small row"
    if b[0] < a[0] and b[1] > a[1]:
        n = a[0] - b[0]
        return f"{n} large control{'s' if n > 1 else ''} become{'' if n > 1 else 's'} small, with labels"
    if (a[0], a[1]) == (b[0], b[1]) and b[2] < a[2] - 4:
        return "small controls drop their labels, or a box narrows"
    return "rows rearranged, narrower"


for path in sys.argv[1:]:
    name = os.path.basename(path)[:-4].replace("_", " ")
    name = {"Design": "PivotTable Design"}.get(name, name)
    rows = []
    prev = None
    start = None
    for b in blocks(path):
        gs = {g[0]: (g[1], form(g[2])) for g in b["groups"]}
        win = b["px"] / SCALE
        if prev is None:
            start = gs
        else:
            for n, (w, f) in gs.items():
                pw, pf = last[n]
                if pf != f or w < pw - 10:
                    rows.append((win, n, pw, w, describe(pf, f, pw, w)))
                    last[n] = (w, f)
        if prev is None:
            last = dict(gs)
        prev = gs
    print(f"### {name} (folding)")
    print()
    print("At 2,000 px: " + ", ".join(f"{n} {w / SCALE:.0f}" for n, (w, f) in start.items()) + ".")
    print()
    print("| Window | Group | Width | What changes |")
    print("| --- | --- | --- | --- |")
    for win, n, pw, w, d in rows:
        print(f"| {win:.0f} | {n} | {pw / SCALE:.0f} → {w / SCALE:.0f} | {d} |")
    print()
