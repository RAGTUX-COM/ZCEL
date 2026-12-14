"""Reduces the sweeps of fold2.ps1 to steps: at each window width where a
group changes, the group, its width (logical px) and its form before and
after. Form: F = folded; otherwise L<n> large, S<n> small, the small
controls' total width as a hint of labels dropped, and g<w> a gallery."""
import sys, os

sys.stdout.reconfigure(encoding="utf-8")
SCALE = 1.75


def form(ctrls):
    if len(ctrls) == 1 and ctrls[0][0] == "Menu Item" and ctrls[0][3] >= 160:
        return "F"
    large = sum(1 for c in ctrls if c[3] >= 100 and c[0] != "Group")
    small = [c for c in ctrls if 30 <= c[3] < 100]
    gal = [c for c in ctrls if c[0] == "Group"]
    s = f"L{large}S{len(small)}"
    s += f" s{sum(c[4] for c in small) / SCALE:.0f}"
    for g in gal:
        s += f" g{g[4] / SCALE:.0f}"
    return s


def blocks(path):
    cur = None
    for line in open(path, encoding="utf-8-sig"):
        line = line.rstrip("\n")
        if line.startswith("W "):
            if cur:
                yield cur
            parts = line.split()
            cur = {"pt": int(parts[1]), "px": int(parts[2]) if parts[2].isdigit() else 0, "groups": []}
        elif line.startswith("G~"):
            _, name, w = line.split("~")
            cur["groups"].append([name, int(w), []])
        elif line.startswith("C~"):
            f = line.split("~")
            cur["groups"][-1][2].append((f[1], f[2], f[3], int(f[4]), int(f[5])))
    if cur:
        yield cur


def main():
  for path in sys.argv[1:]:
    print("==", os.path.basename(path))
    prev = None
    for b in blocks(path):
        gs = {g[0]: (g[1], form(g[2])) for g in b["groups"]}
        win = b["px"] / SCALE
        if prev is None:
            print(f"  start {win:.0f}: " + "; ".join(f"{n} {w / SCALE:.0f} {f}" for n, (w, f) in gs.items()))
        else:
            ch = []
            for n, (w, f) in gs.items():
                pw, pf = prev.get(n, (0, "?"))
                if pf != f or abs(pw - w) > 6:
                    ch.append(f"{n} {pw / SCALE:.0f}->{w / SCALE:.0f} [{pf} -> {f}]")
            if ch:
                print(f"  {win:.0f}: " + "; ".join(ch))
        prev = gs


if __name__ == "__main__":
    main()
