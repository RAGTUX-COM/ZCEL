"""Puts two ActiveX check boxes into a copy of embedded.xlsx, as Excel
writes them. An Excel with ActiveX turned off, as it comes, makes none, but
opens and saves those a file has. Their picture is the embedded object's.

    python tools/oracle/windows/add-activex.py embedded.xlsx out.xlsx

make-objects.ps1 runs it and has Excel save the result.
"""

import re
import struct
import sys
import zipfile

RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MC = "http://schemas.openxmlformats.org/markup-compatibility/2006"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
CLASS = "{8BD21D40-EC42-11CE-9E0D-00AA006002F3}"  # Forms.CheckBox.1
# Shape number, first row and name of each.
BOXES = [(1030, 9, "CheckBox1"), (1031, 14, "CheckBox2")]


def state():
    """A check box as MS-OFORMS (MorphDataControl) stores it: its class,
    its flags, its kind and its size, and its font."""
    given = 1 << 0 | 1 << 6 | 1 << 8 | 1 << 31
    data = struct.pack("<QI4xII", given, 0x2C80081B, 2540, 529)
    data = data[:12] + b"\4\0\0\0" + data[16:]
    font = bytes.fromhex("000218003500000006000080A5000000CC020000") + b"Tahoma\0\0"
    own = bytes.fromhex("401DD28B42ECCE119E0D00AA006002F3")
    return own + struct.pack("<BBH", 0, 2, len(data)) + data + font


def corners(prefix, row):
    def corner(name, col, row):
        inner = f"<xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff>"
        inner += f"<xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff>"
        return f"<{prefix}{name}>{inner}</{prefix}{name}>"

    return corner("from", 1, row) + corner("to", 3, row + 2)


def item(number, row, name, rid):
    start = f'<control shapeId="{number}" r:id="{rid}" name="{name}"'
    look = f'<controlPr defaultSize="0" autoLine="0" r:id="rId21"><anchor moveWithCells="1">{corners("", row)}</anchor></controlPr>'
    return (
        f'<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice Requires="x14">{start}>{look}</control></mc:Choice>'
        f"<mc:Fallback>{start}/></mc:Fallback></mc:AlternateContent>"
    )


def shape(number, row, order):
    return f"""<v:shape id="_x0000_s{number}" type="#_x0000_t75" style='position:absolute;
  margin-left:48pt;margin-top:{row * 15}pt;width:96pt;height:30pt;z-index:{order}' filled="t"
  fillcolor="window [65]" o:insetmode="auto">
  <v:fill color2="window [65]"/>
  <v:imagedata o:relid="rId1" o:title=""/>
  <x:ClientData ObjectType="Pict">
   <x:SizeWithCells/>
   <x:Anchor>
    1, 0, {row}, 0, 3, 0, {row + 2}, 0</x:Anchor>
   <x:CF>Pict</x:CF>
   <x:AutoPict/>
   <x:MapOCX/>
  </x:ClientData>
 </v:shape>"""


def stand_in(drawing, number, row, name):
    """The embedded object's, as another's."""
    xml = re.search(r"<mc:AlternateContent.*?<mc:Fallback/></mc:AlternateContent>", drawing)[0]
    xml = xml.replace("1025", str(number)).replace("Object 1", name)
    xml = re.sub(r"<xdr:from>.*</xdr:to>", corners("xdr:", row), xml)
    return re.sub(r'<a:ext uri="\{FF2B5EF4.*?</a:ext>', "", xml)


def before(text, close, more):
    return text.replace(close, more + close)


def changed(part, text):
    if part == "xl/worksheets/sheet1.xml":
        items = "".join(item(*box, f"rId{20 + 2 * i}") for i, box in enumerate(BOXES))
        listed = f'<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice Requires="x14"><controls>{items}</controls></mc:Choice></mc:AlternateContent>'
        return before(text, "</worksheet>", listed)
    if part == "xl/worksheets/_rels/sheet1.xml.rels":
        more = f'<Relationship Id="rId21" Type="{RELS}/image" Target="../media/image1.emf"/>'
        for i in range(len(BOXES)):
            more += f'<Relationship Id="rId{20 + 2 * i}" Type="{RELS}/control" Target="../activeX/activeX{i + 1}.xml"/>'
        return before(text, "</Relationships>", more)
    if part == "[Content_Types].xml":
        more = "".join(
            f'<Override PartName="/xl/activeX/activeX{i + 1}.{kind}" ContentType="application/vnd.ms-office.activeX{rest}"/>'
            for i in range(len(BOXES))
            for kind, rest in (("xml", "+xml"), ("bin", ""))
        )
        return before(text, "</Types>", more)
    if part == "xl/drawings/vmlDrawing1.vml":
        return before(text, "</xml>", "".join(shape(n, r, 6 + i) for i, (n, r, _) in enumerate(BOXES)))
    if part == "xl/drawings/drawing1.xml":
        return before(text, "</xdr:wsDr>", "".join(stand_in(text, *box) for box in BOXES))
    return text


with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as out:
    for info in src.infolist():
        data = src.read(info)
        if info.filename.endswith((".xml", ".rels", ".vml")):
            data = changed(info.filename, data.decode()).encode()
        out.writestr(info.filename, data)
    for i in range(len(BOXES)):
        name = f"activeX{i + 1}"
        out.writestr(
            f"xl/activeX/{name}.xml",
            f'{HEAD}<ax:ocx ax:classid="{CLASS}" ax:persistence="persistStreamInit" r:id="rId1" '
            f'xmlns:ax="http://schemas.microsoft.com/office/2006/activeX" xmlns:r="{RELS}"/>',
        )
        out.writestr(
            f"xl/activeX/_rels/{name}.xml.rels",
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="http://schemas.microsoft.com/office/2006/relationships/activeXControlBinary" Target="{name}.bin"/></Relationships>',
        )
        out.writestr(f"xl/activeX/{name}.bin", state())
