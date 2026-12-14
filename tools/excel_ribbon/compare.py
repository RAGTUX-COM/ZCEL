"""Compares a UI Automation walk of zcel's ribbon with the same walk of
Excel's, tab by tab: python compare.py <excel walk dir> <zcel walk dir>.
Prints, for each tab, the controls whose kind differs, those only one
side has, and a count of what agrees."""
import csv, sys, os, collections

TABS = "home insert page_layout formulas data review view table_design pivot_analyze pivot_design chart_design chart_format picture_format sparkline".split()

def norm(name):
    return name.replace("...", "").replace("\u2026", "").strip()

def excel_rows(path):
    rows = list(csv.DictReader(open(path, encoding="utf-8-sig"), delimiter="\t", quoting=csv.QUOTE_NONE))
    out = collections.OrderedDict()
    for i, r in enumerate(rows):
        d = int(r["depth"]); t = r["ControlType"]; pats = r["Patterns"] or ""
        if d < 2: continue
        if d == 2 and t == "Group":
            out.setdefault(("group", norm(r["Name"])), ("group", r)); continue
        if r["Name"] in ("More Options", "Open", "") : continue
        # The child button of a split button repeats it.
        parent = next((rows[j] for j in range(i - 1, -1, -1) if int(rows[j]["depth"]) < d), None)
        if parent is not None and parent["ControlType"] in ("SplitButton", "ComboBox", "Spinner"): continue
        if parent is not None and parent["ControlType"] in ("List", "DataGrid", "DataItem", "ListItem", "Menu") : continue
        if t == "SplitButton": kind = "split"
        elif t == "ComboBox": kind = "combo"
        elif t == "CheckBox": kind = "checkbox"
        elif t == "Edit": kind = "edit"
        elif t == "Spinner": kind = "spin"
        elif t in ("List", "DataGrid"): kind = "gallery"
        elif t == "MenuItem": kind = "dropdown"
        elif t == "Button" and "ExpandCollapse" in pats: kind = "dropdown"
        elif t == "Button" and "Toggle" in pats: kind = "toggle"
        elif t == "Button": kind = "button"
        elif t == "Group": kind = "group"
        else: kind = t.lower()
        out.setdefault((None, norm(r["Name"])), (kind, r))
    return out

def zcel_rows(path):
    rows = [l.rstrip("\n").split("\t") for l in open(path, encoding="utf-8-sig")]
    rows = [r + [""] * (9 - len(r)) for r in rows]
    out = collections.OrderedDict()
    in_panel = False
    for i, r in enumerate(rows):
        d = int(r[0]); t = r[1]; name = r[2]; pats = r[8]
        if d == 1: in_panel = (t == "Pane")
        if not in_panel or d < 2: continue
        if d == 2 and t == "Group":
            out.setdefault(("group", norm(name)), ("group", r)); continue
        if name in ("More Options", "More"): continue
        kids = []
        for j in range(i + 1, len(rows)):
            if int(rows[j][0]) <= d: break
            if int(rows[j][0]) == d + 1: kids.append(rows[j])
        parent = next((rows[j] for j in range(i - 1, -1, -1) if int(rows[j][0]) < d), None)
        if parent is not None and int(parent[0]) >= 3: continue
        if t == "Group" and any(k[2] == "More Options" for k in kids): kind = "split"
        elif t == "ComboBox": kind = "combo"
        elif t == "CheckBox": kind = "checkbox"
        elif t == "Edit": kind = "edit"
        elif t == "Spinner": kind = "spin"
        elif t == "List": kind = "gallery"
        elif t == "Button" and "ExpandCollapse" in pats: kind = "dropdown"
        elif t == "Button" and "Toggle" in pats: kind = "toggle"
        elif t == "Button": kind = "button"
        else: kind = t.lower()
        out.setdefault((None, norm(name)), (kind, r))
    return out

def main(excel_dir, zcel_dir):
    total = collections.Counter()
    for tab in TABS:
        e = excel_rows(os.path.join(excel_dir, tab + ".tsv"))
        z = zcel_rows(os.path.join(zcel_dir, tab + ".tsv"))
        same = [k for k in z if k in e and z[k][0] == e[k][0]]
        differ = [(k, e[k][0], z[k][0]) for k in z if k in e and z[k][0] != e[k][0]]
        only_z = [k for k in z if k not in e]
        only_e = [k for k in e if k not in z]
        en = [(k[1], e[k][1]["IsEnabled"], z[k][1][3]) for k in same if k[0] is None and e[k][1]["IsEnabled"] != z[k][1][3]]
        total.update(same=len(same), differ=len(differ), only_zcel=len(only_z), only_excel=len(only_e))
        print(f"## {tab}: {len(same)} agree, {len(differ)} differ in kind, {len(only_z)} only in zcel, {len(only_e)} only in Excel")
        for k, a, b in differ: print(f"  kind: {k[1]}: Excel {a}, zcel {b}")
        for k in only_z: print(f"  only zcel: {z[k][0]} {k[1]}")
        print("  only Excel: " + "; ".join(f"{e[k][0]} {k[1]}" for k in only_e))
        print("  enabled differs (Excel, zcel): " + "; ".join(f"{n} ({a}, {b})" for n, a, b in en))
    print(dict(total))

main(sys.argv[1], sys.argv[2])
