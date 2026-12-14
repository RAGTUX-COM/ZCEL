"""Turns the UIA dumps of walk.ps1 into one row per ribbon control."""
import re, sys, glob, os

LINE = re.compile(r"^( *)\[([^\]]*)\] '(.*?)' key='(.*?)' cls=(\S*) en=(\S+) h=(-?\d+) w=(-?\d+) pat=(\S*)(?: st=(.*?) help=)?")


def parse(path):
    nodes = []
    with open(path, encoding="utf-8", errors="replace") as f:
        lines = f.read().splitlines()
    if not lines:
        return "", []
    tab = lines[0]
    for ln in lines[1:]:
        m = LINE.match(ln)
        if not m:
            continue
        ind, typ, name, key, cls, en, h, w, pat, st = m.groups()
        nodes.append(dict(depth=len(ind) // 2, typ=typ, name=name, key=key, cls=cls,
                          en=en == "True", h=int(h), w=int(w), pat=pat, st=st or ""))
    # children
    for i, n in enumerate(nodes):
        n["kids"] = []
        for j in range(i + 1, len(nodes)):
            if nodes[j]["depth"] <= n["depth"]:
                break
            if nodes[j]["depth"] == n["depth"] + 1:
                n["kids"].append(nodes[j])
    return tab, nodes


def size(n):
    return "large" if n["h"] >= 100 else "small"


def kind(n):
    t, cls, pat = n["typ"], n["cls"], n["pat"]
    if cls == "NetUISimpleButton" and n["h"] <= 30:
        return "launcher"
    if t == "SplitButton":
        return "split"
    if t == "ComboBox":
        return "combo"
    if t.lower().replace(" ", "") == "checkbox":
        return "checkbox"
    if t == "Spinner":
        return "spin"
    if t == "Edit Box":
        return "textbox"
    if t == "Menu Item" and "ExpandCollapse" in pat:
        return "dropdown"
    if t == "Button" and "Toggle" in pat:
        return "toggle"
    if t == "Button":
        return "button"
    if t == "Radio Button":
        return "radio"
    return t


def controls(group):
    out = []
    for k in group["kids"]:
        if k["typ"] in ("Group", "Pane", "Tool Bar", "Custom") or (k["typ"] == "Menu Item" and k["name"] == "" ):
            # gallery or a box of controls
            grid = any(g["typ"] in ("Data Grid", "List") for g in walk(k))
            if grid:
                out.append(("gallery", size_of_gallery(k), k["name"] or "(gallery)", k["key"] or key_in(k), k["en"], ""))
                continue
            out.extend(controls(k))
            continue
        if k["typ"] in ("Text", "Image", "Separator") or (k["name"] in ("More", "Less") and not k["key"]):
            continue
        st = k["st"]
        tog = "on" if "toggle=On" in st else ""
        val = re.search(r"value=([^;]*);", st)
        extra = tog or (("value=" + val.group(1)) if val and val.group(1) else "")
        out.append((kind(k), size(k), k["name"], k["key"], k["en"], extra))
    return out


def walk(n):
    for k in n["kids"]:
        yield k
        yield from walk(k)


def key_in(n):
    for k in walk(n):
        if k["key"]:
            return k["key"]
    return ""


def size_of_gallery(n):
    return "inline" if n["h"] >= 90 else "small"


def main(outdir, prefix_filter=None):
    rows = []
    for path in sorted(glob.glob(os.path.join(outdir, "*-*.txt"))):
        base = os.path.basename(path)[:-4]
        prefix, tabname = base.split("-", 1)
        if tabname in ("tablist", "Sheet1", "Sheet2") or prefix in ("window",):
            continue
        tab, nodes = parse(path)
        top = [n for n in nodes if n["depth"] == 1]
        for t in top:
            for g in t["kids"]:
                if g["typ"] != "Group":
                    continue
                for (k, s, name, key, en, extra) in controls(g):
                    rows.append((prefix, tab, g["name"], g["key"], k, s, name, key, "" if en else "disabled", extra))
    for r in rows:
        print("\t".join(str(x) for x in r))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main(sys.argv[1])
