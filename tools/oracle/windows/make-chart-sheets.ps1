# Has Excel for Windows make the chart sheets zcel shows and saves
# (crates/zcel_io/tests/chart_sheets.rs):
#
#   pwsh tools/oracle/windows/make-chart-sheets.ps1
#
# chart-sheets.xlsx has Chart1, made of the selection as F11 makes one;
# Moved, an embedded chart moved to a sheet of its own with Move Chart, its
# tab red and its zoom 60 rather than to fit; and Sheet1, their data.
#
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$excel = Start-OwnExcel -Seconds 200
try {
    $excel.DisplayAlerts = $false
    $book = $excel.Workbooks.Add()
    $sheet = $book.Sheets(1)
    $rows = @(@('Month', 'North', 'South'), @('Jan', 10, 30), @('Feb', 40, 25), @('Mar', 25, 15))
    for ($r = 0; $r -lt 4; $r++) {
        for ($c = 0; $c -lt 3; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
    }
    $null = $sheet.Range('A1:C4').Select()
    $null = $book.Charts.Add()
    $sheet.Activate()
    $null = $sheet.Range('A1:C4').Select()
    $moved = $sheet.Shapes.AddChart2(-1, 51).Chart.Location(1, 'Moved')
    $moved.Tab.Color = 255
    $excel.ActiveWindow.Zoom = 60
    $book.SaveAs("$Out\chart-sheets.xlsx", 51)
    'wrote chart-sheets.xlsx'
} finally {
    Stop-OwnExcel $excel
}
