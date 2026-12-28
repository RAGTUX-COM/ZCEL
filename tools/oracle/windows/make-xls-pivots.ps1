# Has Excel for Windows save as .xls some of the workbooks with PivotTables
# of crates/zcel_io/tests/fixtures/excel-oracle and fixtures/xlsb, open each
# again and save what it reads of it as .xls.xlsx, into
# crates/zcel_io/tests/fixtures/xls-pivots (or $Out), so that a test can load
# the one and the other and compare what zcel holds of them. Two more are made
# here:
#   pivots-sources  tables of cells, whole columns, names of the workbook and
#                   of a sheet, and a table, two of them as Excel 2000 and
#                   Excel 2002 made them, one with a field without its list
#   pivots-protected  one whose structure is protected, which Excel saves
#                   encrypted, the caches too
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\xls-pivots",
    [string] $Only = '*'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$fixtures = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures"
$twins = 'formatted-pivot', 'pivot-calc-item-formula', 'pivot-charts', 'pivot-filter2-two-raw',
    'pivot-group-months', 'pivot-shared-calcitem', 'pivots-odd', 'pivots-ranges'

function Save-Both($w, [string] $name) {
    $w.RemovePersonalInformation = $true
    $w.CheckCompatibility = $false
    $w.SaveAs("$Out\$name.xls", 56)
    $w.Close($false)
    $w = $x.Workbooks.Open("$Out\$name.xls", 0, $true)
    $w.RemovePersonalInformation = $true
    $w.CheckCompatibility = $false
    $w.SaveAs("$Out\$name.xls.xlsx", 51)
    $w.Close($false)
    "$name"
}

function Fill($s) {
    $rows = @('Kind', 'Place', 'Count'), @('a', 'x', '1'), @('b', 'y', '2'), @('a', 'y', '3'), @('c', 'x', '4')
    for ($r = 0; $r -lt 5; $r++) {
        for ($c = 0; $c -lt 3; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string] $rows[$r][$c] }
    }
}

function Add-Pivot($w, $source, [string] $name, [string] $at, [int] $version) {
    $t = $w.PivotCaches().Create(1, $source, $version).CreatePivotTable("Tables!$at", $name, $true, $version)
    $t.PivotFields('Kind').Orientation = 1
    $t.PivotFields('Place').Orientation = 2
    [void] $t.AddDataField($t.PivotFields('Count'), 'Total', -4157)
    $t
}

$x = Start-OwnExcel -Seconds 900 -PrivateDesktop
try {
    $x.AutomationSecurity = 3
    foreach ($name in $twins | Where-Object { $_ -like $Only }) {
        $from = "$fixtures\excel-oracle\$name.xlsx"
        if (-not (Test-Path $from)) { $from = "$fixtures\xlsb\$name.xlsx" }
        Save-Both $x.Workbooks.Open([IO.Path]::GetFullPath($from), 0, $true) $name
    }

    if ('pivots-protected' -like $Only) {
        $from = [IO.Path]::GetFullPath("$fixtures\excel-oracle\pivot-group-months.xlsx")
        $w = $x.Workbooks.Open($from, 0, $true)
        $w.Protect([Type]::Missing, $true)
        Save-Both $w 'pivots-protected'
    }

    if ('pivots-sources' -like $Only) {
        $w = $x.Workbooks.Add()
        $s = $w.Sheets(1)
        $s.Name = 'Data'
        Fill $s
        [void] $w.Names.Add('Src', '=Data!$A$1:$C$5')
        [void] $s.Names.Add('Own', '=Data!$A$1:$C$5')
        $other = $w.Sheets.Add()
        $other.Name = "Gr$([char] 0xF6)ber"
        Fill $other
        $listed = $w.Sheets.Add()
        $listed.Name = 'Listed'
        Fill $listed
        $listed.ListObjects.Add(1, $listed.Range('A1:C5'), [Type]::Missing, 1).Name = 'Rows'
        $w.Sheets.Add().Name = 'Tables'
        [void] (Add-Pivot $w 'Src' 'ByName' 'R3C1' 6)
        [void] (Add-Pivot $w 'Data!Own' 'ByOwn' 'R13C1' 6)
        [void] (Add-Pivot $w 'Rows' 'ByTable' 'R23C1' 6)
        $t = Add-Pivot $w "'$($other.Name)'!R1C1:R5C3" 'ByCells' 'R33C1' 6
        $t.PivotFields('Kind').EnableItemSelection = $false
        [void] (Add-Pivot $w $s.Range('A:C') 'ByColumns' 'R43C1' 6)
        [void] (Add-Pivot $w 'Data!R1C1:R5C3' 'Of2002' 'R3C8' 1)
        [void] (Add-Pivot $w 'Data!R1C1:R5C3' 'Of2000' 'R13C8' 0)
        Save-Both $w 'pivots-sources'
    }
} finally {
    Stop-OwnExcel $x
}
