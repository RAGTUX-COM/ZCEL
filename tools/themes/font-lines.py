"""Lists what the tables of the measured fonts say of a line, into
font-lines.tsv beside this file: for each font of row-heights.tsv and
row-heights-by-size.tsv that Windows has a file of, its units to the em,
the OS/2 table's Windows ascent and descent, the hhea table's ascender,
descender and line gap, and the VDMX rows (pixels to the em, yMax, yMin)
for the measured sizes on screens of 96 and 168 dots per inch. Only the
VDMX group Windows uses is read: the first ratio record for its
character set (1) that is for every ratio or for 1:1.

    python tools/themes/font-lines.py

Runs on Windows, which is where the fonts are; fonts are found through
the registry's list of them. Numbers only are kept, no font data.
"""

import os
import struct
import winreg

HERE = os.path.dirname(os.path.abspath(__file__))
FONTS_KEY = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts"


def installed():
    found = {}
    for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        try:
            key = winreg.OpenKey(root, FONTS_KEY)
        except OSError:
            continue
        index = 0
        while True:
            try:
                name, value, _ = winreg.EnumValue(key, index)
            except OSError:
                break
            index += 1
            path = value
            if not os.path.isabs(path):
                path = os.path.join(os.environ["WINDIR"], "Fonts", value)
            name = name.replace(" (TrueType)", "").replace(" (OpenType)", "")
            found[name.lower()] = path
    return found


def path_of(fonts, name):
    """The regular face: listed by its name, or first of a collection."""
    for listed, path in fonts.items():
        if listed == name.lower() or listed.startswith(name.lower() + " &"):
            return path
    return None


def tables(data, offset):
    count = struct.unpack_from(">H", data, offset + 4)[0]
    found = {}
    for i in range(count):
        tag, _, start, _ = struct.unpack_from(">4sIII", data, offset + 12 + 16 * i)
        found[tag.decode("latin1")] = start
    return found


def face(path):
    data = open(path, "rb").read()
    offset = 0
    if data[:4] == b"ttcf":
        offset = struct.unpack_from(">I", data, 12)[0]
    found = tables(data, offset)
    units = struct.unpack_from(">H", data, found["head"] + 18)[0]
    hhea = struct.unpack_from(">hhh", data, found["hhea"] + 4)
    win = struct.unpack_from(">HH", data, found["OS/2"] + 74)
    device = {}
    if "VDMX" in found:
        at = found["VDMX"]
        ratios = struct.unpack_from(">H", data, at + 4)[0]
        for i in range(ratios):
            charset, x, y_start, y_end = struct.unpack_from(">BBBB", data, at + 6 + 4 * i)
            every = (x, y_start, y_end) == (0, 0, 0)
            if charset == 1 and (every or (x == 1 and y_start <= 1 <= y_end)):
                group = at + struct.unpack_from(">H", data, at + 6 + 4 * ratios + 2 * i)[0]
                rows = struct.unpack_from(">H", data, group)[0]
                for row in range(rows):
                    ppem, y_max, y_min = struct.unpack_from(">Hhh", data, group + 4 + 6 * row)
                    device[ppem] = (y_max, y_min)
                break
    return units, win, hhea, device


def measured():
    sizes = {}
    for name in ("row-heights.tsv", "row-heights-by-size.tsv"):
        for line in open(os.path.join(HERE, name), encoding="utf-8-sig"):
            cells = line.rstrip("\n").split("\t")
            if cells[0] in ("theme", "fonts"):
                sizes.setdefault(cells[2], set()).add(float(cells[3]))
            elif cells[0] == "size":
                sizes.setdefault(cells[1], set()).add(float(cells[2]))
    return sizes


def main():
    fonts = installed()
    head = "font\tunitsPerEm\twinAscent\twinDescent\thheaAscender\thheaDescender\thheaLineGap\tVDMX (ppem:yMax:yMin)"
    lines = [head]
    for name, sizes in sorted(measured().items()):
        path = path_of(fonts, name)
        if path is None:
            print("no file:", name)
            continue
        units, win, hhea, device = face(path)
        ppems = {int(size * dpi / 72 + 0.5) for size in sizes for dpi in (96, 168)}
        rows = ",".join(
            f"{ppem}:{device[ppem][0]}:{device[ppem][1]}" for ppem in sorted(ppems) if ppem in device
        )
        lines.append("\t".join(map(str, [name, units, *win, *hhea, rows])))
    with open(os.path.join(HERE, "font-lines.tsv"), "w", encoding="utf-8", newline="\n") as out:
        out.write("\n".join(lines) + "\n")
    print("wrote", len(lines) - 1)


if __name__ == "__main__":
    main()
