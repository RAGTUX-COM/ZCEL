"""Writes crates/zcel_io/src/theme/parts.tsv, what Excel writes into a
theme part for each effect set, font set and theme of its galleries beyond
the names and colours of tools/themes/themes.tsv:

    pwsh tools/oracle/windows/make-theme-effects.ps1 -Out measured
    python3 tools/themes/parts.py measured > crates/zcel_io/src/theme/parts.tsv

Its lines, in the galleries' orders, which were read from Excel through UI
Automation:

    scripts  number  fonts of the other scripts, as elements
    fonts    label   name  heading latin  its scripts  body latin  its scripts
    effects  label   the format scheme
    theme    label   fonts label  the format scheme  what follows the schemes

A fonts label starting with "theme:" is that theme's own pair. A fill with
a picture is written as a plain fill in the same place: the pictures are
Microsoft's and are not taken. Grunge Texture, which is nothing else, is
left out.
"""

import os
import re
import sys

EFFECTS = [
    "Office 2007 - 2010", "Subtle Solids", "Banded Edge", "Smokey Glass", "Glow Edge",
    "Frosted Glass", "Top Shadow", "Inset", "Milk Glass", "Riblet", "Reflection",
    "Extreme Shadow", "Glossy",
]
THEMES = [
    "Office 2013 - 2022 Theme", "Facet", "Gallery", "Integral", "Ion", "Ion Boardroom",
    "Organic", "Retrospect", "Slice", "Wisp",
]
FONTS = [
    "Office 2013 - 2022", "Office 2007 - 2010", "Calibri", "Arial", "Corbel", "Candara",
    "Franklin Gothic", "Century Gothic", "Tw Cen MT", "Cambria", "Garamond", "Georgia",
    "Century Schoolbook", "Calibri-Cambria", "Arial-Times New Roman", "Calibri Light-Constantia",
    "Century Gothic-Palatino Linotype", "Tw Cen MT-Rockwell", "Times New Roman-Arial",
    "Constantia-Franklin Gothic Book", "Consolas-Verdana", "Arial Black-Arial",
    "Garamond-TrebuchetMs", "Gill Sans MT", "TrebuchetMs",
]
PLAIN = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'

folder = sys.argv[1]
scripts, lines = {}, []


def part(name):
    with open(os.path.join(folder, name + ".xml"), encoding="utf-8") as file:
        return file.read()


def element(xml, tag):
    return re.search(f"<a:{tag}[ >].*?</a:{tag}>", xml, re.S).group(0)


def effects(xml):
    scheme = re.sub(r"<a:blipFill.*?</a:blipFill>", PLAIN, element(xml, "fmtScheme"), flags=re.S)
    assert "r:embed" not in scheme
    return scheme


def fonts(label, xml):
    scheme = element(xml, "fontScheme")
    name = re.match(r'<a:fontScheme name="([^"]*)">', scheme).group(1)
    row, whole = ["fonts", label, name], ""
    for tag in ("majorFont", "minorFont"):
        inner = re.match(f"<a:{tag}>(<a:latin [^>]*/>)(.*)</a:{tag}>$", element(scheme, tag), re.S)
        latin, rest = inner.groups()
        if rest not in scripts:
            scripts[rest] = str(len(scripts))
            lines.append(["scripts", scripts[rest], rest])
        row += [latin, scripts[rest]]
        whole += f"<a:{tag}>{latin}{rest}</a:{tag}>"
    assert scheme == f'<a:fontScheme name="{name}">{whole}</a:fontScheme>', label
    lines.append(row)


def theme(label, xml, pair):
    rest = xml[xml.index("</a:themeElements>") + len("</a:themeElements>") : xml.index("</a:theme>")]
    lines.append(["theme", label, pair, effects(xml), rest])


# The theme of a new workbook is the galleries' Office.
new = part("theme-new")
fonts("Office", new)
for label in FONTS:
    fonts(label, part("fonts-" + label))
lines.append(["effects", "Office", effects(new)])
for label in EFFECTS:
    lines.append(["effects", label, effects(part("effects-" + label))])
theme("Office", new, "Office")
for label in THEMES:
    xml = part("theme-" + label)
    fonts("theme:" + label, xml)
    theme(label, xml, "theme:" + label)

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
for line in lines:
    assert not any("\t" in field or "\n" in field for field in line)
    print("\t".join(line))
