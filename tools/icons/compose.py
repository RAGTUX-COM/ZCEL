"""Writes the icons zcel composes from two icons into assets/icons/zcel/,
and the SOURCE file there that says what each is made of.

    python tools/icons/compose.py <clone> [<commit>]

<clone> is a clone of github.com/microsoft/fluentui-system-icons that has
<commit> (by default the one assets/icons/fluent/SOURCE names). A
composed icon is a first icon (one of Fluent's, or zcel's own drawing of
a sparkline) with its lower-right quarter cut away, and a second, one of
Fluent's filled icons, drawn smaller in that corner: the way Fluent
builds `table_add` from `table` and `add`. Fluent's icons are MIT,
Copyright (c) 2020 Microsoft Corporation.

The files are single-colour (#212121), as GPUI paints an SVG as a mask
in the element's text colour.
"""
import os
import re
import subprocess
import sys

COMMIT = "e4d15eae757a9b04c9b22186c0b1806f7a7134cc"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "icons", "zcel")

# name: (base, badge, sizes)
ICONS = {
    "conditional_formatting": ("table", "data_bar_horizontal", (32, 16)),
    "pivot_table": ("table", "arrow_rotate_clockwise", (32, 16)),
    "print_area": ("print", "select_object", (32, 16)),
    "print_titles": ("print", "table_freeze_row", (32, 16)),
    "calculate_sheet": ("calculator", "document", (16,)),
    "custom_views": ("table", "eye", (32, 16)),
    "data_validation": ("table", "checkmark", (32, 16)),
    "check_performance": ("table", "top_speed", (32, 16)),
    "protect_sheet": ("document", "lock_closed", (32, 16)),
    "protect_workbook": ("book", "lock_closed", (32, 16)),
    "allow_edit_ranges": ("table", "lock_open", (32, 16)),
    "pivot_field_settings": ("table", "settings", (16,)),
    "chart_element_add": ("data_bar_vertical", "add", (32, 16)),
    "select_data": ("table", "select_object", (32, 16)),
    "change_chart_type": ("data_bar_vertical", "arrow_swap", (32, 16)),
    "picture_in_cell": ("image", "table_cell_center", (32, 16)),
    "picture_corrections": ("image", "brightness_high", (32, 16)),
    "picture_transparency": ("image", "circle_half_fill", (32, 16)),
    "screenshot": ("window", "camera", (32, 16)),
    # Its base is zcel's own drawing of a sparkline.
    "sparkline_edit_data": ("zcel_sparkline_line", "edit", (32, 16)),
}

# For an icon of each size: where the cut starts, where the badge goes and
# how large it is, and the sizes to look for the base and the badge in,
# best first.
GEOMETRY = {
    32: {"cut": 15.0, "at": 16.0, "badge": 16.0, "base": (32, 28, 24, 48), "badges": (16, 20, 12, 24)},
    16: {"cut": 6.5, "at": 7.5, "badge": 8.5, "base": (16, 20, 24), "badges": (12, 16, 20)},
}


SOURCE = """The icons in this folder are zcel's own, under zcel's licence (MIT OR
Apache-2.0), named as Fluent UI System Icons are. None is taken from
Excel or drawn from a picture of Excel's.

Those not listed below are drawn by zcel on Fluent's grid: a stroke of
2 px in a 32 px icon and of 1 px in a 16 px one, round joins, one colour.

Those listed below are composed by tools/icons/compose.py: the first
file with its lower-right quarter cut away, and the second drawn
smaller in that corner. The files named ic_fluent_ are from Fluent UI
System Icons, https://github.com/microsoft/fluentui-system-icons, at
commit {commit}, Copyright (c) 2020
Microsoft Corporation, under the MIT licence, whose text is in
../fluent/LICENSE; that notice applies to the composed files beside
zcel's own.

"""


def listing(clone, commit):
    out = subprocess.run(
        ["git", "-C", clone, "ls-tree", "-r", "--name-only", commit, "assets"],
        check=True, capture_output=True, text=True, encoding="utf-8",
    ).stdout
    return {os.path.basename(p): p for p in out.splitlines() if p.endswith(".svg")}


def read(clone, commit, files, base, sizes, variant):
    """The elements of the first file of `base` among `sizes`, its size and
    its name. A base that starts with `zcel_` is one of zcel's own."""
    for size in sizes:
        if base.startswith("zcel_"):
            name = f"{base}_{size}_{variant}.svg"
            path = os.path.join(OUT, name)
            if os.path.exists(path):
                with open(path, encoding="utf-8") as f:
                    return f.read().splitlines()[1:-1], size, name
            continue
        name = f"ic_fluent_{base}_{size}_{variant}.svg"
        if name in files:
            svg = subprocess.run(
                ["git", "-C", clone, "show", f"{commit}:{files[name]}"],
                check=True, capture_output=True, text=True, encoding="utf-8",
            ).stdout
            box = re.search(r'viewBox="0 0 (\d+) (\d+)"', svg)
            assert box and box.group(1) == box.group(2) == str(size), name
            paths = re.findall(r"<path[^>]*/>", svg)
            assert paths and all('fill="#212121"' in p for p in paths), name
            return paths, size, name
    raise SystemExit(f"no file of {base} ({variant}) at {sizes}")


def num(x):
    return f"{x:.4f}".rstrip("0").rstrip(".")


def compose(clone, commit, files, name, base, badge, size):
    g = GEOMETRY[size]
    base_paths, base_size, base_file = read(clone, commit, files, base, g["base"], "regular")
    badge_paths, badge_size, badge_file = read(clone, commit, files, badge, g["badges"], "filled")
    cut = num(g["cut"])
    lines = [
        f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}" fill="none" xmlns="http://www.w3.org/2000/svg">',
        f'<clipPath id="a"><path d="M0 0H{size}V{cut}H{cut}V{size}H0Z"/></clipPath>',
    ]
    scale = "" if base_size == size else f' transform="scale({num(size / base_size)})"'
    lines.append(f'<g clip-path="url(#a)"><g{scale}>')
    lines += base_paths
    lines.append("</g></g>")
    at = num(g["at"])
    scale = "" if badge_size == g["badge"] else f" scale({num(g['badge'] / badge_size)})"
    lines.append(f'<g transform="translate({at} {at}){scale}">')
    lines += badge_paths
    lines.append("</g>")
    lines.append("</svg>")
    return "\n".join(lines) + "\n", base_file, badge_file


def main():
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    clone = sys.argv[1]
    commit = sys.argv[2] if len(sys.argv) > 2 else COMMIT
    out = OUT
    os.makedirs(out, exist_ok=True)
    files = listing(clone, commit)
    made = []
    for name, (base, badge, sizes) in sorted(ICONS.items()):
        for size in sizes:
            svg, base_file, badge_file = compose(clone, commit, files, name, base, badge, size)
            file = f"zcel_{name}_{size}_regular.svg"
            with open(os.path.join(out, file), "w", encoding="utf-8", newline="\n") as f:
                f.write(svg)
            made.append(f"{file}: {base_file} + {badge_file}")
    with open(os.path.join(out, "SOURCE"), "w", encoding="utf-8", newline="\n") as f:
        f.write(SOURCE.format(commit=commit) + "\n".join(made) + "\n")
    print(f"composed {len(made)} icons from {commit}")


if __name__ == "__main__":
    main()
