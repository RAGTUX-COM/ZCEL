"""Writes two workbooks with connections to data that is nowhere, for
make-xlsb-connections.ps1 to have Excel save: `connections.xlsx`, with
connections of every kind Excel makes itself, and three query tables, and
`connection-pivot.xlsx`, a PivotTable of one. Excel cannot make them without
the data.

python tools/oracle/windows/make-xlsb-connections.py dir
"""

import pathlib
import re
import sys
import zipfile

MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
OFFICE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006/"
SHEET = "application/vnd.openxmlformats-officedocument.spreadsheetml."
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
STORE = (
    '<dbPr connection="Provider=SQLOLEDB.1;Integrated Security=SSPI;Initial Catalog=Shop;'
    'Data Source=server.example" command="&quot;Shop&quot;.&quot;dbo&quot;.&quot;Orders&quot;" commandType="3"/>'
)


def connection(number, name, kind, inner, attributes=""):
    return (
        f'<connection id="{number}" name="{name}" type="{kind}" refreshedVersion="6"'
        f"{' ' + attributes if attributes else ''}>{inner}</connection>"
    )


CONNECTIONS = [
    connection(
        1, "sales", 6,
        r'<textPr codePage="65001" sourceFile="C:\Data\sales.txt" decimal="," thousands="." tab="0" semicolon="1" consecutive="1" qualifier="singleQuote" delimiter="|" firstRow="3"><textFields count="4"><textField/><textField type="text"/><textField type="DMY"/><textField type="skip"/></textFields></textPr>',
        'background="1" saveData="1" description="Sales of the month"',
    ),
    connection(
        2, "fixed", 6,
        r'<textPr fileType="dos" delimited="0" prompt="0" qualifier="none" sourceFile="C:\Data\fixed.txt"><textFields count="3"><textField type="YMD"/><textField position="5"/><textField type="MYD" position="9"/></textFields></textPr>',
        'saveData="1"',
    ),
    connection(
        3, "page", 4,
        '<webPr sourceData="1" parsePre="1" consecutive="1" firstRow="1" xl2000="1" textDates="1" url="http://www.example.com/a.htm" post="q=[&quot;what&quot;]&amp;n=[&quot;where&quot;]" editPage="http://www.example.com/b.htm" htmlTables="1" htmlFormat="all"><tables count="4"><x v="2"/><s v="prices"/><m/><x v="5"/></tables></webPr><parameters count="2"><parameter name="what" parameterType="value" string="figs"/><parameter name="where" parameterType="cell" refreshOnChange="1" cell="Page!$B$2"/></parameters>',
        'background="1" interval="15" refreshOnLoad="1" saveData="1"',
    ),
    connection(4, "xml page", 4, '<webPr xml="1" sourceData="1" url="http://www.example.com/a.xml" htmlTables="1"/>'),
    connection(
        5, "store", 5, STORE,
        r'keepAlive="1" background="1" refreshOnLoad="1" saveData="1" odcFile="C:\Data\store.odc" description="Orders" reconnectionMethod="2" credentials="none" minRefreshableVersion="3"',
    ),
    connection(
        6, "asks", 1,
        '<dbPr connection="DSN=Shop;UID=reader;" command="SELECT * FROM Orders WHERE item=? AND n=? AND ok=? AND i=? AND x=?" serverCommand="SELECT 1"/><parameters count="5"><parameter name="item" sqlType="12" prompt="Which item?"/><parameter name="n" sqlType="8" parameterType="value" double="1.5"/><parameter name="ok" sqlType="-7" parameterType="value" boolean="1"/><parameter name="i" sqlType="4" parameterType="value" integer="-7"/><parameter name="x"/></parameters>',
        r'saveData="1" sourceFile="C:\Data\shop.mdb" savePassword="1" credentials="stored" singleSignOnId="shop" onlyUseConnectionFile="1" odcFile="C:\Data\asks.odc"',
    ),
    connection(
        7, "cube", 5,
        r'<dbPr connection="Provider=MSOLAP.8;Integrated Security=SSPI;Initial Catalog=Shop;Data Source=server.example" command="Shop" commandType="1"/><olapPr local="1" localConnection="Provider=MSOLAP;Data Source=C:\Data\shop.cub" localRefresh="0" sendLocale="1" rowDrillCount="1000" serverFill="0" serverFont="0"/>',
        'keepAlive="1"',
    ),
    connection(
        8, "Query - Figs", 5,
        '<dbPr connection="Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location=Figs;Extended Properties=&quot;&quot;" command="SELECT * FROM [Figs]"/>',
        'keepAlive="1" saveData="1" description="Connection to the query"',
    ),
    connection(
        9, "quiet", 5,
        '<dbPr connection="Provider=SQLOLEDB.1;Data Source=server.example" command="SELECT 1"/><extLst><ext uri="{DE250136-89BD-433C-8126-D09CA5730AF9}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:connection id="" excludeFromRefreshAll="1"/></ext></extLst>',
        'background="1"',
    ),
    connection(
        10, "old", 6,
        r'<textPr fileType="mac" codePage="437" sourceFile="C:\Data\old.txt" space="1" comma="1"><textFields><textField/></textFields></textPr>',
    ),
]


# A parameter taken from a cell is only in a connection with a query table:
# Excel closes itself when it saves another such one as .xlsb.


def query_table(name, connection, attributes, refresh):
    return (
        f'{HEAD}<queryTable xmlns="{MAIN}" name="{name}" connectionId="{connection}" autoFormatId="16" '
        'applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="1" applyPatternFormats="1" '
        f'applyAlignmentFormats="0" applyWidthHeightFormats="0" {attributes}>{refresh}</queryTable>'
    )


def relationships(*all):
    list = "".join(
        f'<Relationship Id="rId{i}" Type="{kind}" Target="{target}"/>' for i, (kind, target) in enumerate(all, 1)
    )
    return f'{HEAD}<Relationships xmlns="{PACKAGE}relationships">{list}</Relationships>'


def sheet(columns, tail=""):
    rows = "".join(
        f'<row r="{row}">'
        + "".join(
            f'<c r="{column}{row}" t="inlineStr"><is><t>{f"h{i}" if row == 1 else f"{column}{row}"}</t></is></c>'
            for i, column in enumerate(columns, 1)
        )
        + "</row>"
        for row in (1, 2, 3)
    )
    return f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheetData>{rows}</sheetData>{tail}</worksheet>'


def parts():
    yield "_rels/.rels", relationships((f"{OFFICE}/officeDocument", "xl/workbook.xml"))
    # Excel leaves out a query table whose cells have no name of its own,
    # and refuses a file with a table whose query has none.
    names = [("page_1", 2, "", "Page!$A$1:$B$3"), ("sales", 0, "", "Data!$A$1:$D$3"), ("store", 1, ' hidden="1"', "Table!$A$1:$B$3")]
    names = "".join(
        f'<definedName name="{name}" localSheetId="{at}"{hidden}>{cells}</definedName>' for name, at, hidden, cells in names
    )
    sheets = "".join(f'<sheet name="{n}" sheetId="{i}" r:id="rId{i}"/>' for i, n in enumerate(["Data", "Table", "Page"], 1))
    yield (
        "xl/workbook.xml",
        f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{sheets}</sheets><definedNames>{names}</definedNames></workbook>',
    )
    yield "xl/_rels/workbook.xml.rels", relationships(
        *[(f"{OFFICE}/worksheet", f"worksheets/sheet{i}.xml") for i in (1, 2, 3)], (f"{OFFICE}/connections", "connections.xml")
    )
    query = f"{OFFICE}/queryTable"
    yield "xl/worksheets/sheet1.xml", sheet("ABCD")
    yield "xl/worksheets/_rels/sheet1.xml.rels", relationships((query, "../queryTables/queryTable1.xml"))
    yield "xl/worksheets/sheet2.xml", sheet("ABC", '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>')
    yield "xl/worksheets/_rels/sheet2.xml.rels", relationships((f"{OFFICE}/table", "../tables/table1.xml"))
    columns = "".join(f'<tableColumn id="{i}" uniqueName="{i}" name="h{i}" queryTableFieldId="{i}"/>' for i in (1, 2, 3))
    yield (
        "xl/tables/table1.xml",
        f'{HEAD}<table xmlns="{MAIN}" id="1" name="Orders" displayName="Orders" ref="A1:C3" tableType="queryTable" totalsRowShown="0"><autoFilter ref="A1:C3"/><tableColumns count="3">{columns}</tableColumns><tableStyleInfo name="TableStyleMedium2" showRowStripes="1"/></table>',
    )
    yield "xl/tables/_rels/table1.xml.rels", relationships((query, "../queryTables/queryTable2.xml"))
    yield "xl/worksheets/sheet3.xml", sheet("AB")
    yield "xl/worksheets/_rels/sheet3.xml.rels", relationships((query, "../queryTables/queryTable3.xml"))
    yield "xl/connections.xml", f'{HEAD}<connections xmlns="{MAIN}">{"".join(CONNECTIONS)}</connections>'
    yield "xl/queryTables/queryTable1.xml", query_table(
        "sales", 1,
        'headers="0" fillFormulas="1" growShrinkType="overwriteClear" adjustColumnWidth="0" preserveFormatting="0"',
        '<queryTableRefresh nextId="7"><queryTableFields count="4"><queryTableField id="1" name="h1"/><queryTableField id="2" name="h2"/><queryTableField id="3" name="h3"/><queryTableField id="4" dataBound="0" fillFormulas="1"/></queryTableFields></queryTableRefresh>',
    )
    yield "xl/queryTables/queryTable2.xml", query_table(
        "store", 5,
        'refreshOnLoad="1"',
        '<queryTableRefresh nextId="6" unboundColumnsRight="1"><queryTableFields count="4"><queryTableField id="1" name="h1" tableColumnId="1"/><queryTableField id="2" name="h2" tableColumnId="2"/><queryTableField id="3" dataBound="0" tableColumnId="3"/><queryTableField id="4" name="h9" clipped="1"/></queryTableFields><queryTableDeletedFields count="2"><deletedField name="old"/><deletedField name="older"/></queryTableDeletedFields></queryTableRefresh>',
    )
    yield "xl/queryTables/queryTable3.xml", query_table(
        "page 1", 3,
        'disableRefresh="1" disableEdit="1" firstBackgroundRefresh="1" growShrinkType="insertClear" removeDataOnSave="1" refreshOnLoad="1"',
        '<queryTableRefresh nextId="5" headersInLastRefresh="0" preserveSortFilterLayout="0" fieldIdWrapped="1" minimumVersion="3"><queryTableFields count="2"><queryTableField id="1" name="h1"/><queryTableField id="2" name="h2"/></queryTableFields></queryTableRefresh>',
    )


def kind_of(name):
    for start, kind in [
        ("xl/workbook", "sheet.main"),
        ("xl/worksheets/", "worksheet"),
        ("xl/tables/", "table"),
        ("xl/queryTables/", "queryTable"),
        ("xl/connections", "connections"),
    ]:
        if name.startswith(start) and not name.endswith(".rels"):
            return f'<Override PartName="/{name}" ContentType="{SHEET}{kind}+xml"/>'
    return ""


def write(path, all):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as out:
        for name, data in all:
            out.writestr(name, data)


def main():
    to = pathlib.Path(sys.argv[1])
    to.mkdir(parents=True, exist_ok=True)
    all = list(parts())
    types = (
        f'{HEAD}<Types xmlns="{PACKAGE}content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Default Extension="xml" ContentType="application/xml"/>{"".join(kind_of(name) for name, _ in all)}</Types>'
    )
    write(to / "connections.xlsx", [("[Content_Types].xml", types), *all])

    # A PivotTable of cells, said to be of a connection.
    fixtures = pathlib.Path(__file__).parents[3] / "crates/zcel_io/tests/fixtures/excel-oracle"
    all = []
    with zipfile.ZipFile(fixtures / "pivot-filter2-less.xlsx") as source:
        for name in source.namelist():
            text = source.read(name).decode("utf-8")
            if name.endswith("pivotCacheDefinition1.xml"):
                text = re.sub("<cacheSource.*?</cacheSource>", '<cacheSource type="external" connectionId="1"/>', text)
                text = text.replace(' refreshOnLoad="1"', "")
            elif name == "xl/_rels/workbook.xml.rels":
                entry = f'<Relationship Id="rId99" Type="{OFFICE}/connections" Target="connections.xml"/>'
                text = text.replace("</Relationships>", f"{entry}</Relationships>")
            elif name == "[Content_Types].xml":
                text = text.replace("</Types>", f'{kind_of("xl/connections.xml")}</Types>')
            all.append((name, text))
    list_ = connection(1, "store", 5, STORE, 'background="1" saveData="1"')
    all.append(("xl/connections.xml", f'{HEAD}<connections xmlns="{MAIN}">{list_}</connections>'))
    write(to / "connection-pivot.xlsx", all)


main()
