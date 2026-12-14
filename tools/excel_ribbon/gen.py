"""Builds the mapping tables of docs/design-ribbon.md from the UIA dumps,
mapping.py and the list of Fluent icon files.

    python gen.py <dumps> <fluent-names.txt> > tables.md

<dumps> holds walk.ps1's output in out/ and fold.ps1's in fold/;
<fluent-names.txt> lists the Fluent file names without the ic_fluent_
prefix and the .svg suffix, one per line. needed.txt, the files to copy,
is written into <dumps>."""
import sys, os, re
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import summarize
from mapping import M, OUT

sys.stdout.reconfigure(encoding="utf-8")
HERE = os.path.dirname(os.path.abspath(__file__))
DUMPS = sys.argv[1] if len(sys.argv) > 1 else HERE
NAMES_FILE = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, "..", "fluent-names.txt")
NAMES = set(open(NAMES_FILE, encoding="utf-8").read().split())

SOURCES = [
    ("base", "Home"), ("base", "Insert"), ("base", "Page_Layout"), ("base", "Formulas"),
    ("base", "Data"), ("base", "Review"), ("base", "View"),
    ("table", "Table_Design"), ("pivot", "PivotTable_Analyze"), ("pivot", "Design"),
    ("chart", "Chart_Design"), ("chart", "Format"),
]
EXTRA = [("fold/picture-tab.txt", "Picture Format"), ("fold/sparkline-tab.txt", "Sparkline")]
TITLES = {"Design": "PivotTable Design", "Format": "Chart Format"}
CONTEXT = {"Table Design": "a cell of a table", "PivotTable Analyze": "a cell of a PivotTable",
           "Design": "a cell of a PivotTable", "Chart Design": "a chart",
           "Format": "a chart", "Picture Format": "a picture", "Sparkline": "a cell with a sparkline"}


def load(path):
    tab, nodes = summarize.parse(path)
    m = re.match(r"TAB '(.*?)' key=(.*)", tab)
    name, key = m.group(1), m.group(2)
    top = [n for n in nodes if n["depth"] == 1]
    groups = []
    for t in top:
        for g in t["kids"]:
            if g["typ"] != "Group":
                continue
            groups.append((g["name"], g["key"], summarize.controls(g)))
    return name, key, groups


def tip(key, tabkey):
    k = key.replace("Alt, ", "")
    return k


def icon_variants(base, large, toggle):
    if not base:
        return ""
    sizes_large = [32, 28, 24, 48]
    sizes_small = [16, 20]
    out = []

    def pick(sizes, want):
        for s in sizes:
            if f"{base}_{s}_regular" in NAMES:
                NEEDED.add(f"{base}_{s}_regular")
                if toggle and f"{base}_{s}_filled" in NAMES:
                    NEEDED.add(f"{base}_{s}_filled")
                return str(s) if s == want else f"{s}→{want}"
        return None
    parts = []
    if large:
        p = pick(sizes_large, 32)
        parts.append(p or "none at 24+")
    p = pick(sizes_small, 16)
    parts.append(p or "none at 16/20")
    fill = ""
    if toggle:
        fill = ", filled" if any(f"{base}_{s}_filled" in NAMES for s in (16, 20, 24, 28, 32)) else ", no filled"
    return f"`{base}` {'/'.join(parts)}{fill}"


def key_for(tabname, gname, label, kind, keytip, seen):
    k = f"{tabname}|{gname}|{label}"
    if kind == "launcher" and k in seen:
        k += "|launcher"
    if gname == "Sheet Options" and label in ("View", "Print"):
        k += "|" + keytip.split(",")[-1].strip().replace(" ", "")
    return k


tabs = []
for prefix, t in SOURCES:
    tabs.append(load(os.path.join(DUMPS, "out", f"{prefix}-{t}.txt")))
for path, _ in EXTRA:
    full = os.path.join(DUMPS, path)
    if os.path.exists(full):
        tabs.append(load(full))

NEEDED = set()
counts = {"mapped": 0, "missing": 0, "out": 0}
unknown = []
noicon = []
lines = []
for name, tkey, groups in tabs:
    title = TITLES.get(name, name)
    ctx = CONTEXT.get(name)
    lines.append(f"### {title}" + (" (contextual)" if ctx else ""))
    lines.append("")
    lines.append(f"KeyTip {tip(tkey, '')}." + (f" Shown while the selection is {ctx}." if ctx else ""))
    lines.append("")
    lines.append("| # | Group | Control | Kind | Size | KeyTip | zcel | Shown | Icon |")
    lines.append("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    n = 0
    for gname, gkey, ctrls in groups:
        seen = set()
        rows = []
        for (kind, size, label, keytip, en, extra) in ctrls:
            k = key_for(name, gname, label, kind, keytip, seen)
            seen.add(f"{name}|{gname}|{label}")
            if k not in M:
                unknown.append(k)
                act, icon, note = None, "", "UNMAPPED"
            else:
                act, icon, note = M[k]
            rows.append((kind, size, label, keytip, act, icon, note, extra))
        mapped_in_group = any(r[4] not in (None, OUT) for r in rows)
        first = True
        for (kind, size, label, keytip, act, icon, note, extra) in rows:
            n += 1
            if act == OUT:
                counts["out"] += 1
                zc, shown = f"out of scope ({note})" if note else "out of scope", "left out"
            elif act is None:
                counts["missing"] += 1
                zc = "missing"
                shown = "disabled" if mapped_in_group else "left out"
            else:
                counts["mapped"] += 1
                zc, shown = act, "yes"
            if kind == "launcher":
                ic = "`launcher` (ours, 16)"
            elif kind in ("checkbox",):
                ic = "none (check box)"
            elif kind in ("combo", "textbox", "spin"):
                ic = "none (field)"
            elif kind == "gallery":
                ic = "none (gallery of previews)"
            elif icon:
                ic = icon_variants(icon, size == "large", kind == "toggle" or extra == "on")
                if note.startswith("accent"):
                    ic += "; " + note
                if "none" in ic:
                    noicon.append((title, gname, label, icon))
            else:
                ic = note if note and act != OUT and note not in ("launcher",) else ("n/a" if act == OUT else "")
                if act != OUT:
                    noicon.append((title, gname, label, note))
            lab = label.replace("|", "\\|")
            if gname == "Sheet Options" and label in ("View", "Print"):
                lab = ("Gridlines " if keytip.endswith("G") else "Headings ") + label
            kd = kind + (" (on)" if extra == "on" else "")
            lines.append(f"| {n} | {gname if first else ''} | {lab} | {kd} | {size} | {tip(keytip, tkey)} | {zc} | {shown} | {ic} |")
            first = False
    lines.append("")

print("\n".join(lines))
print("<!-- counts", counts, "-->")
if unknown:
    print("<!-- UNKNOWN", unknown, "-->")
open(os.path.join(DUMPS, "needed.txt"), "w").write("\n".join(sorted(NEEDED)) + "\n")
print("<!-- NOICON -->")
print("| Tab | Group | Control | What to do |")
print("| --- | --- | --- | --- |")
seen_rows = set()
for (t, g, c, what) in noicon:
    if (t, g, c) in seen_rows:
        continue
    seen_rows.add((t, g, c))
    what = what or "text only"
    if what in ("checkbox", "combo", "spin box", "text field", "gallery") or what.startswith("checkbox"):
        continue
    print(f"| {t} | {g} | {c} | {what} |")
