# Has Excel for Windows save as .xlsb some of the workbooks with PivotTables,
# slicers and timelines of crates/zcel_io/tests/fixtures/excel-oracle, into
# crates/zcel_io/tests/fixtures/xlsb (or $Out), so that a test can load the
# one and the other and compare what zcel holds of them. Three more are made
# here, saved as .xlsx and .xlsb:
#   pivots-odd     dates counted from 1904, a field of every kind of value,
#                  one with a name of its own, formulas of fields and items
#                  whose names need quotes, one item found by its place
#   pivots-ranges  a table of several ranges
#   slicers-styles slicers and timelines with styles of the workbook's own,
#                  sorted, and with items without data hidden or first
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\xlsb",
    [string] $Only = '*'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$from = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
$twins = 'pivot-calc-item-formula', 'pivot-charts', 'pivot-filter2-two-raw', 'pivot-group-months',
    'pivot-options-auto-refresh', 'pivot-shared-calcitem', 'pivot-show-rank-desc', 'formatted-pivot',
    'slicers-pivot', 'slicers-settings', 'slicers-table', 'slicers-timeline', 'slicers-timelines'

function Save-Both($w, [string] $name) {
    $w.CheckCompatibility = $false
    $w.SaveAs("$Out\$name.xlsx", 51)
    $w.SaveAs("$Out\$name.xlsb", 50)
    $w.Close($false)
    "$name"
}

# A cell with a value of its own kind, whatever the language of Excel.
function Set-Cell($s, [int] $row, [int] $column, $value) {
    if ($null -eq $value) { return }
    $cell = $s.Cells($row, $column)
    if ($value -is [string]) { $cell.Value2 = [string] $value }
    elseif ($value -is [bool]) { $cell.Formula = "=$value".ToUpperInvariant() }
    else { $cell.Formula = ([double] $value).ToString([cultureinfo]::InvariantCulture) }
}

$x = Start-OwnExcel -Seconds 900
try {
    $x.AutomationSecurity = 3
    foreach ($name in $twins | Where-Object { $_ -like $Only }) {
        $w = $x.Workbooks.Open([IO.Path]::GetFullPath("$from\$name.xlsx"), 0, $true)
        $w.RemovePersonalInformation = $true
        $w.CheckCompatibility = $false
        $w.SaveAs("$Out\$name.xlsb", 50)
        $w.Close($false)
        "$name"
    }

    if ('pivots-odd' -like $Only) {
        $w = $x.Workbooks.Add()
        $w.RemovePersonalInformation = $true
        $w.Date1904 = $true
        $s = $w.Sheets(1)
        $s.Name = 'Data'
        $rows = @('Item', 'Mixed', 'Date', 'Unit Price', "O'Neil"),
            @('Apples', 'North', 43538.5, 120, 10), @('a b', $null, 43569, 80.25, 7),
            @("x'y", $true, 43600, 95, 9), @('Apples', 5, 43631, 40, 3), @('A1', 2.5, 43662, 150, 12)
        for ($r = 0; $r -lt $rows.Count; $r++) {
            for ($c = 0; $c -lt 5; $c++) { Set-Cell $s ($r + 1) ($c + 1) $rows[$r][$c] }
        }
        $s.Range('C2:C6').NumberFormat = 'yyyy-mm-dd'
        $s.Range('B6').Formula = '=1/0'
        $p = $w.Sheets.Add()
        $p.Name = 'Tables'
        $pt = $w.PivotCaches().Create(1, 'Data!R1C1:R6C5', 6).CreatePivotTable('Tables!R3C1', 'Formulas', $true, 6)
        $pt.PivotFields('Item').Orientation = 1
        [void] $pt.AddDataField($pt.PivotFields("O'Neil"))
        [void] $pt.CalculatedFields().Add('Total', "='Unit Price'*'O''Neil'", $true)
        [void] $pt.CalculatedFields().Add('Some', "=IF('Unit Price'>90,ROUND('O''Neil',1),-Total)", $true)
        [void] $pt.AddDataField($pt.PivotFields('Some'))
        $items = $pt.PivotFields('Item').CalculatedItems()
        [void] $items.Add('Both', "=Apples+'a b'", $true)
        [void] $items.Add('Quoted', "=IF('x''y'>3,SUM('A1',Both),0)", $true)
        [void] $items.Add('First', '=Item[1]*2', $true)
        $pt = $w.PivotCaches().Create(1, 'Data!R1C1:R6C5', 6).CreatePivotTable('Tables!R3C8', 'Kinds', $true, 6)
        $pt.PivotFields('Mixed').Orientation = 1
        $pt.PivotFields('Mixed').Caption = 'Of all kinds'
        $pt.PivotFields('Date').Orientation = 2
        [void] $pt.AddDataField($pt.PivotFields('Unit Price'))
        Save-Both $w 'pivots-odd'
    }

    if ('pivots-ranges' -like $Only) {
        $w = $x.Workbooks.Add()
        $w.RemovePersonalInformation = $true
        $s = $w.Sheets(1)
        $s.Name = 'North'
        $rows = @('', 'Q1', 'Q2'), @('Apples', 1, 2), @('Pears', 3, 4)
        for ($r = 0; $r -lt 3; $r++) {
            for ($c = 0; $c -lt 3; $c++) {
                Set-Cell $s ($r + 1) ($c + 1) $rows[$r][$c]
                Set-Cell $s ($r + 11) ($c + 1) $rows[$r][$c]
            }
        }
        $p = $w.Sheets.Add()
        $p.Name = 'Table'
        [object[,]] $ranges = [object[,]]::new(2, 2)
        $ranges[0, 0] = 'North!R1C1:R3C3'
        $ranges[0, 1] = 'First'
        $ranges[1, 0] = 'North!R11C1:R13C3'
        $ranges[1, 1] = 'Second'
        $cache = $w.PivotCaches().Create(3, $ranges, 6)
        [void] $cache.CreatePivotTable('Table!R3C1', 'Ranges', $true, 6)
        Save-Both $w 'pivots-ranges'
    }

    if ('slicers-styles' -like $Only) {
        $w = $x.Workbooks.Open([IO.Path]::GetFullPath("$from\slicers-timelines.xlsx"), 0, $true)
        $w.RemovePersonalInformation = $true
        $style = $w.TableStyles.Item('SlicerStyleLight2').Duplicate('My slicer')
        $style.TableStyleElements(1).Font.Bold = $true
        $style.TableStyleElements(28).Interior.Color = 255
        $style = $w.TableStyles.Item('TimeSlicerStyleLight2').Duplicate('My timeline')
        $style.TableStyleElements(1).Font.Bold = $true
        $w.DefaultSlicerStyle = 'SlicerStyleDark3'
        $place = 0
        foreach ($cache in $w.SlicerCaches) {
            if ($cache.SlicerCacheType -eq 2) {
                $cache.Slicers(1).Style = 'My timeline'
                continue
            }
            $cache.Slicers(1).Style = 'My slicer'
            $cache.SortUsingCustomLists = $false
            $cache.SortItems = 3
            $cache.CrossFilterType = @(4, 3, 1)[$place++ % 3]
        }
        Save-Both $w 'slicers-styles'
    }
} finally { Stop-OwnExcel $x }
