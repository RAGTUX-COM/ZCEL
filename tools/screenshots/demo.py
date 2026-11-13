"""Writes the workbook the README screenshots show.

    uv run --with openpyxl tools/screenshots/demo.py demo.xlsx

The numbers are made up. Open the result in zcel, size the window to 1280 by 800
logical pixels and capture it; tools/screenshots/capture.ps1 does that on
Windows.
"""

import sys

from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from openpyxl.formatting.rule import ColorScaleRule, DataBarRule
from openpyxl.styles import Border, Font, PatternFill, Side
from openpyxl.worksheet.table import Table, TableStyleInfo

MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"]
LINES = [
    ("Product sales", [42_300, 45_100, 47_800, 51_200, 49_900, 55_400]),
    ("Services", [12_800, 13_400, 12_900, 14_700, 15_300, 16_100]),
    ("Licences", [8_200, 8_200, 8_900, 8_900, 9_400, 9_400]),
    ("Support plans", [5_100, 5_300, 5_600, 5_600, 5_900, 6_200]),
    ("Training", [2_400, 1_900, 3_100, 2_700, 3_500, 4_000]),
]


def main(path: str) -> None:
    wb = Workbook()
    ws = wb.active
    ws.title = "Revenue"

    ws["A1"] = "Revenue by line, first half"
    ws["A1"].font = Font(size=16, bold=True)
    ws.row_dimensions[1].height = 24

    header = ["Line", *MONTHS, "Total", "Share", "Growth"]
    ws.append([])
    ws.append(header)
    first = 4
    for i, (name, values) in enumerate(LINES):
        r = first + i
        ws.append([name, *values])
        ws.cell(r, 8, f"=SUM(B{r}:G{r})")
        ws.cell(r, 9, f"=H{r}/SUM($H${first}:$H${first + len(LINES) - 1})")
        ws.cell(r, 10, f"=G{r}/B{r}-1")
    last = first + len(LINES) - 1
    total = last + 1
    ws.cell(total, 1, "Total")
    for c in range(2, 9):
        col = ws.cell(3, c).column_letter
        ws.cell(total, c, f"=SUM({col}{first}:{col}{last})")
    ws.cell(total, 10, f"=G{total}/B{total}-1")

    table = Table(displayName="Revenue", ref=f"A3:J{last}")
    table.tableStyleInfo = TableStyleInfo(name="TableStyleMedium2", showRowStripes=True)
    ws.add_table(table)

    money = '#,##0;[Red]-#,##0'
    for row in ws.iter_rows(min_row=first, max_row=total, min_col=2, max_col=8):
        for cell in row:
            cell.number_format = money
    for r in range(first, total + 1):
        ws.cell(r, 9).number_format = "0.0%"
        ws.cell(r, 10).number_format = "+0.0%;[Red]-0.0%"
    bold = Font(bold=True)
    top = Border(top=Side(style="thin"), bottom=Side(style="double"))
    for c in range(1, 11):
        ws.cell(total, c).font = bold
        ws.cell(total, c).border = top

    ws.conditional_formatting.add(
        f"H{first}:H{last}",
        DataBarRule(start_type="min", end_type="max", color="5B9BD5"),
    )
    ws.conditional_formatting.add(
        f"J{first}:J{last}",
        ColorScaleRule(
            start_type="min", start_color="F8696B",
            mid_type="percentile", mid_value=50, mid_color="FFEB84",
            end_type="max", end_color="63BE7B",
        ),
    )

    ws["L3"] = "Target growth"
    ws["L3"].font = bold
    ws["M3"] = 0.15
    ws["M3"].number_format = "0%"
    ws["M3"].fill = PatternFill("solid", fgColor="FFF2CC")
    ws["L4"] = "Lines on target"
    ws["M4"] = f'=COUNTIF(J{first}:J{last},">="&M3)'
    ws["L5"] = "Best month"
    ws["M5"] = f'=INDEX(B3:G3,MATCH(MAX(B{total}:G{total}),B{total}:G{total},0))'
    ws["L6"] = "Above average"
    ws["M6"] = f'=TEXTJOIN(", ",TRUE,FILTER(A{first}:A{last},H{first}:H{last}>AVERAGE(H{first}:H{last})))'

    ws.column_dimensions["A"].width = 16
    # Wide enough for each header beside its filter button.
    for col in "BCDEFG":
        ws.column_dimensions[col].width = 10
    ws.column_dimensions["H"].width = 11
    ws.column_dimensions["I"].width = 10
    ws.column_dimensions["J"].width = 11
    ws.column_dimensions["K"].width = 3
    ws.column_dimensions["L"].width = 15
    ws.column_dimensions["M"].width = 16

    chart = BarChart()
    chart.type = "col"
    chart.grouping = "stacked"
    chart.overlap = 100
    chart.title = "Monthly revenue by line"
    data = Reference(ws, min_col=1, max_col=7, min_row=first, max_row=last)
    chart.add_data(data, from_rows=True, titles_from_data=True)
    chart.set_categories(Reference(ws, min_col=2, max_col=7, min_row=3))
    chart.height = 7
    chart.width = 16
    ws.add_chart(chart, f"A{total + 2}")

    ws.freeze_panes = "A4"
    wb.save(path)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "demo.xlsx")
