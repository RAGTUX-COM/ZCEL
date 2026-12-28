"""Writes the folding tables of docs/design-ribbon.md from the sweeps of
rows.ps1, the same sweeps steps.py reduces to the generated Rust files.

    python tables.py <folder of rows.ps1 output>

prints a section a tab: the groups' widths at the sweep's widest window,
then a row for each change of a group's template with the window width
(logical pixels) at which it was first seen, the group's width before and
after and what changed. A group the sweep never saw folded is listed
under the table: Excel leaves it open and scrolls the band.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import steps as st

NAMES = {
    "home": "Home", "insert": "Insert", "page_layout": "Page Layout", "formulas": "Formulas",
    "data": "Data", "review": "Review", "view": "View", "table_design": "Table Design",
    "pivot_analyze": "PivotTable Analyze", "pivot_design": "PivotTable Design",
    "chart_design": "Chart Design", "chart_format": "Chart Format",
    "picture_format": "Picture Format", "sparkline": "Sparkline", "shape_format": "Shape Format",
    "pivot_chart_analyze": "PivotChart Analyze", "slicer": "Slicer", "timeline": "Timeline", "equation": "Equation",
    "smartart_design": "SmartArt Design",
}


def counts(group):
    """Large controls, small ones with a label, small ones without, and
    the width of the widest control that is neither (a gallery's band)."""
    large = labelled = bare = band = 0
    for _name, cls, w, h, _y, _x in group["ctrls"]:
        if cls == "NetUISimpleButton":
            continue
        if h >= 120:
            large += 1
        elif h > 60:
            band = max(band, w)
        elif w > 80:
            labelled += 1
        else:
            bare += 1
    return large, labelled, bare, band


def describe(before, after):
    a, b = counts(before), counts(after)
    if st.shape(after) == "folded":
        return "folds into one button"
    if a[3] and b[3]:
        return f"gallery narrows ({a[3] / st.SCALE:.0f} to {b[3] / st.SCALE:.0f} px)"
    if a[3] and not b[3]:
        return "gallery becomes a large dropdown" if b[0] > a[0] else "gallery becomes a small row"
    if b[0] < a[0]:
        n = a[0] - b[0]
        return f"{n} large control{'s' if n > 1 else ''} become{'' if n > 1 else 's'} small"
    if b[2] > a[2]:
        n = b[2] - a[2]
        return f"{n} small control{'s' if n > 1 else ''} drop{'' if n > 1 else 's'} the label"
    if after["w"] < before["w"]:
        return "a box narrows, or the rows are rearranged"
    return "rearranged with the group beside it"


def main(folder):
    sys.stdout.reconfigure(encoding="utf-8")
    for file, tab in st.swept(folder, st.TABS + st.NOT_YET):
        snaps = [s for s in st.parse(os.path.join(folder, file + ".txt")) if s["groups"]]
        first = snaps[0]
        print(f"### {NAMES[tab]} (folding)\n")
        wide = ", ".join(f"{g['name']} {g['w'] / st.SCALE:.0f}" for g in first["groups"])
        print(f"At {first['pts'] * 4 / 3:,.0f} px: {wide}.\n")
        print("| Window | Group | Width | What changes |")
        print("| --- | --- | --- | --- |")
        last = {g["name"]: g for g in first["groups"]}
        folded = set()
        for snap in snaps[1:]:
            for g in snap["groups"]:
                was = last[g["name"]]
                if st.shape(was) != st.shape(g):
                    win = snap["pts"] * 4 / 3
                    print(f"| {win:.0f} | {g['name']} | {was['w'] / st.SCALE:.0f} → {g['w'] / st.SCALE:.0f} | {describe(was, g)} |")
                    last[g["name"]] = g
                    if st.shape(g) == "folded":
                        folded.add(g["name"])
        open_ = [g["name"] for g in first["groups"] if g["name"] not in folded]
        if open_:
            print(f"\nNever folded: {', '.join(open_)}.")
        print()


if __name__ == "__main__":
    main(sys.argv[1])
