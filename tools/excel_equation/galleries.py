"""Puts what the collect scripts read of Excel's Equation tab on lines.

    python tools/excel_equation/galleries.py <folder of the JSON> <out.tsv>

Each line is a kind and its fields, parted by tabs:

    S  gallery  heading  name  width  OMML     an entry of a Structures gallery
    B  name     OMML                           a built-in equation
    Y  set      subset   name  character       a symbol

`width` is how many tiles wide Excel shows the entry (1 or 2). The test
`the_galleries_are_written` of zcel_io (ignored; see the README) makes
`crates/zcel_core/src/math/gallery.txt` of the lines.
"""

import json
import sys
from pathlib import Path


def one_line(text: str) -> str:
    return text.replace("\r", "").replace("\n", " ").replace("\t", " ")


def main() -> None:
    folder, out = Path(sys.argv[1]), Path(sys.argv[2])
    read = lambda name: json.loads((folder / name).read_text(encoding="utf-8"))
    lines = []
    for gallery in read("structures.json")["galleries"]:
        narrow = min(e["tile_width_px"] for e in gallery["entries"])
        for entry in gallery["entries"]:
            width = 2 if entry["tile_width_px"] >= 1.5 * narrow else 1
            fields = [gallery["name"], entry["heading"], entry["label"], str(width)]
            lines.append("\t".join(["S", *fields, one_line(entry["omml"])]))
    for entry in read("equations.json")["gallery"]["entries"]:
        lines.append("\t".join(["B", entry["heading"], one_line(entry["omml"])]))
    for group in read("symbols.json")["sets"]:
        for entry in group["entries"]:
            fields = [group["name"], entry["subset"], entry["label"], entry["text"]]
            lines.append("\t".join(["Y", *fields]))
    out.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
