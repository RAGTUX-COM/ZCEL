"""Makes assets/unicode/ from the Unicode Character Database:

    python tools/unicode/names.py UnicodeData.txt Blocks.txt

names.z is a zlib stream of lines "HEX;NAME", one for each character that
has a name of its own, in order (the ideographs and the Hangul syllables,
which are named by rule, are left out); blocks.txt has the lines of
Blocks.txt without its comments. The two files are at
https://www.unicode.org/Public/<version>/ucd/; assets/unicode/SOURCE says
which version was taken.
"""

import pathlib
import sys
import zlib

data, blocks = (pathlib.Path(p).read_text(encoding="utf-8") for p in sys.argv[1:3])
out = pathlib.Path(__file__).resolve().parents[2] / "assets" / "unicode"

names = []
for line in data.splitlines():
    code, name = line.split(";")[:2]
    if not name.startswith(("<", "CJK COMPATIBILITY IDEOGRAPH-")):
        names.append(f"{int(code, 16):X};{name}\n")
(out / "names.z").write_bytes(zlib.compress("".join(names).encode(), 9))

rows = [r for r in blocks.splitlines() if r and not r.startswith("#")]
(out / "blocks.txt").write_text("\n".join(rows) + "\n", encoding="utf-8", newline="\n")
