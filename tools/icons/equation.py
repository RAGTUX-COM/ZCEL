"""Draws the icons of the Equation tab: zcel's own, of lines and boxes.

    python tools/icons/equation.py      (then: just icons)

Each is drawn on a 16-unit square and written at 16 and 32 pixels into
assets/icons/zcel/. A dashed box stands for a place to type in.
"""

import re
from pathlib import Path

OUT = Path(__file__).resolve().parents[2] / "assets" / "icons" / "zcel"


def box(x, y, w, h):
    return ("box", x, y, w, h)


def line(d):
    return ("line", d)


ICONS = {
    "fraction": [box(5, 1.5, 6, 5), line("M3 8H13"), box(5, 9.5, 6, 5)],
    "script": [box(2, 5.5, 7, 8), box(10.5, 2, 4, 4.5)],
    "radical": [line("M1.5 9L3 8.5L5 13.5L7 2.5H14.5"), box(8.5, 5, 5.5, 8)],
    "integral": [
        line("M7 2.6C6 2.2 5.2 2.8 5 4L3.6 12C3.4 13.2 2.6 13.8 1.6 13.4"),
        box(8.5, 4.5, 6, 7),
    ],
    "large_operator": [line("M7.5 4V2.5H1.5L5 8L1.5 13.5H7.5V12"), box(9.5, 4.5, 5, 7)],
    "bracket": [
        line("M4 1.5C2 4 2 12 4 14.5"),
        box(5.5, 4, 5, 8),
        line("M12 1.5C14 4 14 12 12 14.5"),
    ],
    "function": [
        line("M1.5 8C2.5 3.5 4 3.5 5 8C6 12.5 7.5 12.5 8.5 8"),
        box(10, 4.5, 4.5, 7),
    ],
    "accent": [line("M5.5 4L8 1.5L10.5 4"), box(4.5, 6, 7, 8)],
    "limit": [box(3.5, 1.5, 9, 7), box(5.5, 10.5, 5, 4)],
    "operator": [box(5.5, 1.5, 5, 5), line("M2 10.5H14M11 7.5L14 10.5L11 13.5")],
    "matrix": [box(2, 2, 5, 5), box(9, 2, 5, 5), box(2, 9, 5, 5), box(9, 9, 5, 5)],
    "professional": [line("M5.5 2.5L8 6L10.5 2.5M3.5 8H12.5M6 10.5H10L6 13.5H10")],
    "linear": [line("M2 5L4.5 11M4.5 5L2 11M9.5 3.5L6.5 12.5M11.5 5H14.5L11.5 11H14.5")],
    "normal_text": [line("M3 3.5H13M8 3.5V13M6 13H10")],
}


def svg(parts, size):
    k = size / 16
    width = 1 if size == 16 else 2
    pen = f'stroke="#212121" stroke-width="{width:g}" stroke-linecap="round" stroke-linejoin="round"'
    out = [
        f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}" fill="none" '
        'xmlns="http://www.w3.org/2000/svg">'
    ]
    for part in parts:
        if part[0] == "box":
            x, y, w, h = (v * k for v in part[1:])
            dash = f"{1.5 * k:g} {1.2 * k:g}"
            out.append(
                f'<rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" {pen} '
                f'stroke-dasharray="{dash}"/>'
            )
        else:
            d = re.sub(r"-?\d+(\.\d+)?", lambda m: f"{float(m[0]) * k:g}", part[1])
            out.append(f'<path d="{d}" {pen}/>')
    out.append("</svg>")
    return "\n".join(out) + "\n"


def main():
    for name, parts in ICONS.items():
        for size in (16, 32):
            path = OUT / f"zcel_equation_{name}_{size}_regular.svg"
            path.write_text(svg(parts, size), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
