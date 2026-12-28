"""Reduces the sweeps of rows.ps1 to the two generated Rust files of the
ribbon's fold engine.

    python steps.py <folder of rows.ps1 output> <crates/zcel/src/ribbon>

writes `steps.rs` (the order Excel folds each tab's groups in) and
`fold/measured.rs` (each group's width in each of its templates and the
window width at which each step happened, for the regression test). A tab
with no sweep in the folder keeps what the two files have for it, so one
tab can be measured again alone; so does Header & Footer, whose steps
were read by hand.

A group's templates are told apart by where its controls are and how
large, not by its own width: Excel lets a few groups (`PADDED` below)
keep spare room as padding between two steps, and takes it back before
the next step. Those are told apart by the sizes and rows of their
controls alone, and the width recorded for a template is the narrowest
seen, the one without that padding.
"""
import os
import re
import sys

SCALE = 1.75  # the display scale of the sweeps: physical px per logical px
PADDED = {"Queries & Connections", "Accessibility", "PivotTable Styles", "Timeline Styles"}
TABS = [
    ("Home-cells", "home"),
    ("Insert-cells", "insert"),
    ("Page_Layout-cells", "page_layout"),
    ("Formulas-cells", "formulas"),
    ("Data-cells", "data"),
    ("Review-cells", "review"),
    ("View-cells", "view"),
    ("Table_Design-table", "table_design"),
    ("PivotTable_Analyze-pivot", "pivot_analyze"),
    ("Design-pivot", "pivot_design"),
    ("Chart_Design-chart", "chart_design"),
    ("Format-chart", "chart_format"),
    ("Picture_Format-picture", "picture_format"),
    ("Sparkline-spark", "sparkline"),
    ("Shape_Format-shape", "shape_format"),
    ("PivotChart_Analyze-pivotchart", "pivot_chart_analyze"),
    ("Slicer-slicer", "slicer"),
    ("Timeline-timeline", "timeline"),
    ("SmartArt_Design-smartart", "smartart_design"),
]
# Tabs Excel has and zcel not yet: tables.py writes their tables, and the
# Rust files leave them out until the tab is there and they move up.
NOT_YET = [("Equation-equation", "equation")]


def parse(path):
    raw = open(path, "rb").read()
    text = raw.decode("utf-16" if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8", "replace")
    snaps = []
    for line in text.splitlines():
        if line.startswith("W "):
            snaps.append({"pts": int(line.split()[1]), "groups": []})
        elif line.startswith("G~"):
            _, name, _x, w, _h = line.split("~")
            snaps[-1]["groups"].append({"name": name, "w": int(w), "ctrls": []})
        elif line.startswith("C~"):
            f = line.split("~")
            snaps[-1]["groups"][-1]["ctrls"].append((f[2], f[3], int(f[6]), int(f[7]), int(f[5]), int(f[4])))
    return snaps


def ident(name):
    return re.sub(r"[^a-z0-9]+", "_", name.lower()).strip("_")


def shape(group):
    """What tells one template of a group from another."""
    ctrls = [c for c in group["ctrls"] if c[1] != "NetUISimpleButton"]
    if len(ctrls) == 1 and ctrls[0][3] == 168:
        return "folded"
    if group["name"] in PADDED:
        return tuple(sorted((c[0], c[2], c[3], c[4]) for c in ctrls))
    return tuple(sorted((c[0], c[2], c[3], c[4], c[5]) for c in ctrls))


def reduce(snaps, tab):
    order = [g["name"] for g in snaps[0]["groups"]]
    shapes = {n: [] for n in order}   # the shapes seen, in order
    widths = {n: [] for n in order}   # the narrowest width of each
    least = {n: [] for n in order}    # (points, template, width) seen again
    steps = []                        # (points, [(group, template)])
    for snap in snaps:
        changed = []
        for g in snap["groups"]:
            s = shape(g)
            seen = shapes[g["name"]]
            if not seen or seen[-1] != s:
                seen.append(s)
                widths[g["name"]].append(g["w"])
                if len(seen) > 1:
                    changed.append((g["name"], "FOLDED" if s == "folded" else str(len(seen) - 1)))
            else:
                least[g["name"]].append((snap["pts"], len(seen) - 1, g["w"]))
        if changed:
            steps.append((snap["pts"], changed))
    # A padded group gives its padding back before the tab's next step.
    # Narrower than the last step Excel squeezes the padding that is left
    # (a collapsed PivotTable Styles goes from 84 px to 62) before its band
    # scrolls: that is no template's width, so those snapshots are left out.
    last = steps[-1][0] if steps else 0
    for n in order:
        for pts, at, w in least[n]:
            if pts >= last:
                widths[n][at] = min(widths[n][at], w)
    groups = []
    for n in order:
        folded = shapes[n][-1] == "folded"
        ws = [w / SCALE for w in widths[n]]
        groups.append((f"{tab}.{ident(n)}", ws[:-1] if folded else ws, ws[-1] if folded else None))
    steps = [(p, [(f"{tab}.{ident(n)}", t) for n, t in ch]) for p, ch in steps]
    return groups, steps


def swept(folder, tabs):
    """Those of `tabs` with a sweep in `folder`."""
    return [(f, t) for f, t in tabs if os.path.exists(os.path.join(folder, f + ".txt"))]


def splice(path, block, name, new):
    """Writes the file at `path` again with the blocks `new` names in place
    of its own; one it has none of goes before what ends the file's list."""
    text = open(path, encoding="utf-8").read()
    for tab, body in new.items():
        old = next((m for m in re.finditer(block, text, re.S | re.M) if m.group(1) == name(tab)), None)
        if old:
            text = text[:old.start()] + body + text[old.end():]
        else:
            last = list(re.finditer(block, text, re.S | re.M))[-1]
            between = "\n" if text[last.end():].strip() == "" else ""
            text = text[:last.end()] + between + body + text[last.end():]
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def main(folder, out):
    orders, widths = {}, {}
    for file, tab in swept(folder, TABS):
        groups, steps = reduce(parse(os.path.join(folder, file + ".txt")), tab)
        rows = ""
        for _pts, changed in steps:
            pairs = ", ".join(f'("{g}", {t})' for g, t in changed)
            rows += f"    Step(&[{pairs}]),\n"
        orders[tab] = f"pub static {tab.upper()}: &[Step] = &[\n{rows}];\n"
        body = f'    Tab {{\n        id: "{tab}",\n        groups: &[\n'
        for gid, ws, folded in groups:
            w = ", ".join(f"{x:.1f}" for x in ws)
            fo = f"Some({folded:.1f})" if folded is not None else "None"
            body += f'            ("{gid}", &[{w}], {fo}),\n'
        body += "        ],\n        steps: &[\n"
        for pts, _ in steps:
            body += f"            {pts * 4 / 3:.1f},\n"
        widths[tab] = body + "        ],\n    },\n"
    # A block's own comment ("read by hand") goes with it.
    order = r"^(?:///[^\n]*\n)*pub static (\w+): &\[Step\] = &\[\n.*?^\];\n"
    splice(os.path.join(out, "steps.rs"), order, str.upper, orders)
    tab = r'^    Tab \{\n        id: "(\w+)",\n.*?^    \},\n'
    splice(os.path.join(out, "fold", "measured.rs"), tab, str, widths)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
