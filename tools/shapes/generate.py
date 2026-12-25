"""Writes crates/zcel_core/src/shape/presets.txt from the standard's
definitions of the preset shapes, `presetShapeDefinitions.xml`, and
warps.txt beside it from those of the transforms of WordArt,
`presetTextWarpDefinitions.xml`:

    python tools/shapes/generate.py presetShapeDefinitions.xml
    python tools/shapes/generate.py presetTextWarpDefinitions.xml

The files are in OfficeOpenXML-DrawingMLGeometries.zip, inside the zip of
ECMA-376 Part 1, 5th edition (December 2016), at
https://ecma-international.org/publications-and-standards/standards/ecma-376/

One line a statement, words separated by spaces:

    @ name                     a shape
    a name value               an adjustment and its default
    g name op x [y [z]]        a guide
    r l t r b                  the rectangle text goes in
    c angle x y                a connection site
    h xy  gx minx maxx gy miny maxy x y      an adjustment handle; `-`
    h pol gr minr maxr ga mina maxa x y      where there is no guide
    p w h fill stroke          a path; w and h `-` for the shape's own,
                               fill n(one), + (norm), l(ighten), L(ess),
                               d(arken), D(arken less); stroke 1 or 0
    M x y, L x y, A wr hr start swing, Q x y x y, C x y x y x y, Z

The standard leaves out upArrow (it has upDownArrow twice): that one is
written here, as downArrow upside down.
"""

import sys
import xml.etree.ElementTree as ET
from pathlib import Path

DIR = Path(__file__).parents[2] / "crates/zcel_core/src/shape"

NOTICE = """\
# The preset shapes of DrawingML, written by tools/shapes/generate.py, which
# says what the lines mean. Do not edit.
#
# The definitions are those of ECMA-376 Part 1, 5th edition (December 2016),
# presetShapeDefinitions.xml, put in another format to implement the
# standard, as its copyright licence permits:
#
# (c) Ecma International. By obtaining and/or copying this work, you (the
# licensee) agree that you have read, understood, and will comply with the
# following terms and conditions. This document may be copied, published and
# distributed to others, and certain derivative works of it may be prepared,
# copied, published, and distributed, in whole or in part, provided that the
# above copyright notice and this Copyright License and Disclaimer are
# included on all such copies and derivative works. The only derivative works
# that are permissible under this Copyright License and Disclaimer are: (i)
# works which incorporate all or portion of this document for the purpose of
# providing commentary or explanation, (ii) works which incorporate all or
# portion of this document for the purpose of incorporating features that
# provide accessibility, (iii) translations of this document into languages
# other than English and into different formats and (iv) works by making use
# of this specification in standard conformant products by implementing (e.g.
# by copy and paste wholly or partly) the functionality therein. However, the
# content of this document itself may not be modified in any way, including by
# removing the copyright notice or references to Ecma International, except as
# required to translate it into languages other than English or into a
# different format. The official version of an Ecma International document is
# the English language version on the Ecma International website. In the event
# of discrepancies between a translated version and the official version, the
# official version shall govern. The limited permissions granted above are
# perpetual and will not be revoked by Ecma International or its successors or
# assigns. This document and the information contained herein is provided on an
# "AS IS" basis and ECMA INTERNATIONAL DISCLAIMS ALL WARRANTIES, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTY THAT THE USE OF THE
# INFORMATION HEREIN WILL NOT INFRINGE ANY OWNERSHIP RIGHTS OR ANY IMPLIED
# WARRANTIES OF MERCHANTABILITY OR FITNESS FOR A PARTICULAR PURPOSE.
"""

UP_ARROW = """\
@ upArrow
a adj1 50000
a adj2 50000
g maxAdj2 */ 100000 h w
g a1 pin 0 adj1 100000
g a2 pin 0 adj2 maxAdj2
g dy2 */ ss a2 100000
g y2 +- t dy2 0
g dx1 */ w a1 200000
g x1 +- hc 0 dx1
g x2 +- hc dx1 0
g dy1 */ x1 dy2 wd2
g y1 +- y2 0 dy1
r x1 y1 x2 b
c 3cd4 hc t
c cd2 l y2
c cd4 hc b
c 0 r y2
h xy adj1 0 100000 - - - x1 b
h xy - - - adj2 0 maxAdj2 l y2
p - - + 1
M l y2
L hc t
L r y2
L x2 y2
L x2 b
L x1 b
L x1 y2
Z
"""

FILLS = {
    "none": "n",
    "norm": "+",
    "lighten": "l",
    "lightenLess": "L",
    "darken": "d",
    "darkenLess": "D",
}


def tag(e):
    return e.tag.rsplit("}", 1)[-1]


def points(e):
    return " ".join(f"{p.get('x')} {p.get('y')}" for p in e)


def shape(e):
    out = [f"@ {tag(e)}"]
    for part in e:
        kind = tag(part)
        if kind == "avLst":
            for g in part:
                out.append(f"a {g.get('name')} {g.get('fmla').split()[1]}")
        elif kind == "gdLst":
            for g in part:
                out.append(f"g {g.get('name')} {' '.join(g.get('fmla').split())}")
        elif kind == "rect":
            out.append("r " + " ".join(part.get(k) for k in "ltrb"))
        elif kind == "cxnLst":
            for c in part:
                out.append(f"c {c.get('ang')} {points(c)}")
        elif kind == "ahLst":
            for h in part:
                xy = tag(h) == "ahXY"
                keys = (
                    ["gdRefX", "minX", "maxX", "gdRefY", "minY", "maxY"]
                    if xy
                    else ["gdRefR", "minR", "maxR", "gdRefAng", "minAng", "maxAng"]
                )
                values = " ".join(h.get(k) or "-" for k in keys)
                out.append(f"h {'xy' if xy else 'pol'} {values} {points(h)}")
        elif kind == "pathLst":
            for p in part:
                fill = FILLS[p.get("fill", "norm")]
                stroke = 0 if p.get("stroke") in ("false", "0") else 1
                out.append(f"p {p.get('w', '-')} {p.get('h', '-')} {fill} {stroke}")
                for c in p:
                    k = tag(c)
                    if k == "close":
                        out.append("Z")
                    elif k == "arcTo":
                        out.append("A " + " ".join(c.get(a) for a in ("wR", "hR", "stAng", "swAng")))
                    else:
                        letter = {"moveTo": "M", "lnTo": "L", "quadBezTo": "Q", "cubicBezTo": "C"}[k]
                        out.append(f"{letter} {points(c)}")
    return "\n".join(out) + "\n"


def main():
    source = Path(sys.argv[1])
    warps = source.stem == "presetTextWarpDefinitions"
    shapes = {}
    for e in ET.parse(source).getroot():
        shapes.setdefault(tag(e), shape(e))
    notice = NOTICE
    if warps:
        notice = notice.replace("# The preset shapes of", "# The transforms of WordArt of").replace(
            "presetShapeDefinitions.xml", source.name
        )
    else:
        shapes["upArrow"] = UP_ARROW
    text = notice + "".join(shapes[name] for name in sorted(shapes))
    out = DIR / ("warps.txt" if warps else "presets.txt")
    out.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(shapes)} shapes, {len(text)} bytes")


main()
