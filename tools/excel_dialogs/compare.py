"""Sets zcel's dialogs beside Excel's.

    python compare.py EXCEL ZCEL [name ...]

EXCEL is the dialogs.txt read.ps1 wrote; ZCEL is the output of
`cargo test -p zcel print_every_dialog -- --ignored --nocapture`.
For each dialog of zcel's that Excel's list has: the controls of both
in order, the names zcel lacks, the access keys that differ.
"""
import sys, re
EXCEL, ZCEL = sys.argv[1], sys.argv[2]
ROLE = {"43": "Button", "44": "CheckBox", "45": "RadioButton", "46": "ComboBox", "42": "TextInput", "41": "Label", "37": "Tab", "33": "ListBox", "20": "Group", "52": "Spin", "62": "SplitButton", "60": "TabList", "35":"Outline"}
def excel():
    out = {}; cur = None; opened = None
    for l in open(EXCEL, encoding="utf-8-sig", errors="replace"):
        l = l.rstrip("\n")
        if l.startswith("open\t"): opened = l.split("\t")[1]
        elif l.startswith("dialog\t"):
            p = l.split("\t"); cur = out.setdefault(opened + " | " + p[2], {"size": p[3], "items": []})
        elif l.startswith("  ") and cur is not None:
            p = l[2:].split("\t")
            if len(p) < 7: continue
            depth, role, name, key, state, value, loc = p[:7]
            st = int(state or 0)
            if st & 0x8000: continue
            if role not in ROLE or not name and role in ("20",): continue
            cur["items"].append((ROLE[role], name, key.replace("ALT", "Alt"), "disabled" if st & 1 else "", "default" if st & 0x100 else ""))
    return out
def zcel():
    out = {}; cur = None
    for l in open(ZCEL, encoding="utf-8", errors="replace"):
        l = l.rstrip("\n")
        if l.startswith("dialog\t"): cur = out.setdefault(l.split("\t")[1], {"items": [], "stops": ""})
        elif l.startswith("  stops\t") and cur is not None: cur["stops"] = l.split("\t", 1)[1]
        elif l.startswith("  ") and cur is not None:
            p = l[2:].split("\t")
            CH = ("Vertical scroll bar","Scroll up","Scroll down","Sheet1","Scroll Tabs Left","Scroll Tabs Right","Tab bar splitter","Horizontal scroll bar","Scroll left","Scroll right","New Sheet","Sheets")
            if len(p) >= 4 and not (p[1] in CH and p[0] in ("ScrollBar","Button","Tab","Splitter","TabList")): cur["items"].append((p[0], p[1], p[2], p[3], ""))
    return out
def norm(s): return re.sub(r"[^a-z0-9]", "", s.lower().replace("\u2026", ""))
e = excel(); z = zcel()
want = sys.argv[3:]
for zn, zd in z.items():
    if want and not any(w.lower() in zn.lower() for w in want): continue
    match = [k for k in e if norm(k.split(" | ")[0]) == norm(zn) or norm(k.split(" | ")[1]) == norm(zn)]
    print("=" * 20, zn, "| Excel:", match or "NOT READ")
    for k in match[:1]:
        ed = e[k]; print("   excel size", ed["size"])
        en = {norm(i[1]): i for i in ed["items"] if i[1]}; znm = {norm(i[1]): i for i in zd["items"] if i[1]}
        print("   EXCEL:", " | ".join(f"{i[0][:5]} {i[1]}{'['+i[2][-1]+']' if i[2] else ''}{'(off)' if i[3] else ''}{'*' if i[4] else ''}" for i in ed["items"]))
        print("   ZCEL :", " | ".join(f"{i[0][:5]} {i[1]}{'['+i[2][-1]+']' if i[2] else ''}{'(off)' if i[3] else ''}" for i in zd["items"]))
        print("   stops:", zd["stops"])
        for n, i in en.items():
            if n not in znm: print("   - zcel lacks:", i[:3])
            elif i[2] and not i[3] and i[2][-1].lower() != (znm[n][2][-1:].lower()): print("   - key differs:", i[1], "excel", i[2], "zcel", znm[n][2] or "none")
        for n, i in znm.items():
            if n not in en and i[0] not in ("Dialog",): print("   + zcel only:", i[:3])
    if not match:
        print("   ZCEL :", " | ".join(f"{i[0][:5]} {i[1]}{'['+i[2][-1]+']' if i[2] else ''}" for i in zd["items"]))
print("Excel dialogs read:", ", ".join(e))
