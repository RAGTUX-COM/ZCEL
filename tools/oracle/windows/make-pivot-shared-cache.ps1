# Has Excel for Windows make two pivot tables reading one cache (as it does
# when a second table is made from the first's PivotCache), change the
# fields of the cache from one of them, and save each state, refreshed:
#
#   pwsh tools/oracle/windows/make-pivot-shared-cache.ps1 [-Out dir]
#
#   pivot-shared-plain.xlsx     "Sales" by City at A3, "Other" by Region and
#                               City at H3, one cache
#   pivot-shared-hand.xlsx      Lyon and Nice grouped in Sales: "City2" is
#                               added to Other too, on no axis, its items
#                               listed
#   pivot-shared-city2.xlsx     then Other by Region and City2, not City
#   pivot-shared-city2-ungrouped.xlsx  then Group1 ungrouped in Sales: City
#                               takes City2's place in Other
#   pivot-shared-calc.xlsx      a calculated field added in Sales: Other has
#                               it, not among its values
#   pivot-shared-calcitem.xlsx  a calculated item of City added in Sales:
#                               Other lists it among City's items
#   pivot-shared-dates-plain.xlsx  both tables by Date
#   pivot-shared-dates.xlsx     Date grouped by months and years in Sales:
#                               in Other the new fields go on the rows
#                               before Date, which stays
#   pivot-shared-numbers-plain.xlsx  Sales by City, Other by Units
#   pivot-shared-numbers.xlsx   Units grouped from 0 by 5 in Other: Sales has
#                               the field grouped too
#   pivot-format-shifted.xlsx   one table by Date, Date grouped by months and
#                               years, Region put on the rows above, North
#                               and South grouped
#                               ("Region2", after the date fields) and the
#                               label Group1 made bold (a format naming
#                               Region2 by its index)
#
# Excel keeps one cache in every case, adding a field to (or taking it
# from) every table that reads it. The default output is
# crates/zcel_io/tests/fixtures/excel-oracle, where
# `a_shared_cache_is_changed_for_every_table_that_reads_it` in
# crates/zcel_io/tests/excel_oracle.rs makes the same changes in zcel and
# compares what is saved.
#
# The files carry the name of the account that ran Excel: scrub them with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace SharedCache -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$x.Visible = $false
$x.DisplayAlerts = $false
$ExcelPid = [uint32]0
[SharedCache.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null

# Excel rejects calls while it is busy (refreshing after an open); retry.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
# Saves a copy of the book as it stands, both tables refreshed.
function Keep($wb, [string] $name) {
    foreach ($t in @(Busy { $wb.Worksheets.Item('Pivot').PivotTables() })) {
        Busy { $t.RefreshTable() } | Out-Null
    }
    Busy { $wb.SaveCopyAs("$Out\$name.xlsx") }
    "${name}.xlsx: $(Busy { $wb.PivotCaches().Count }) cache(s)"
}
function Layout($t, $rows) {
    $n = 1
    foreach ($f in $rows) { Busy { $t.PivotFields($f).Orientation = 1 }; Busy { $t.PivotFields($f).Position = $n }; $n++ }
    Busy { $t.AddDataField($t.PivotFields('Amount'), 'Sum of Amount', -4157) } | Out-Null
}
# The data of make-pivot-hand-groups.ps1; "Sales" at A3 laid out by
# `$rows`, and "Other" at H3 by `$other`, made from Sales's cache. With no
# `$other`, Sales alone.
function Book($rows, $other) {
    $wb = Busy { $x.Workbooks.Add() }
    $ws = Busy { $wb.Worksheets.Item(1) }
    Busy { $ws.Name = 'Data' }
    $data = @(
        @('Region', 'City', 'Amount', 'Units', 'Date'),
        @('North', 'Oslo', 120, 10, '2024-01-15'),
        @('North', 'Kiel', 80, 7, '2024-02-20'),
        @('South', 'Lyon', 95, 9, '2024-04-03'),
        @('South', 'Nice', 40, 3, '2024-05-28'),
        @('North', 'Riga', 150, 12, '2024-07-04'),
        @('East', 'Bern', 60, 5, '2024-08-19'),
        @('East', 'Lyon', 70, 6, '2024-10-01'),
        @('South', 'Nice', 110, 8, '2024-12-24'),
        @('North', 'Oslo', 30, 2, '2025-01-09'),
        @('East', 'Bern', 25, 2, '2025-03-14'),
        @('South', 'Lyon', 105, 9, '2025-06-30'),
        @('North', 'Kiel', 90, 8, '2025-11-11'),
        @('East', 'Riga', 45, 4, '2025-12-02'))
    for ($r = 0; $r -lt $data.Count; $r++) {
        for ($c = 0; $c -lt 5; $c++) {
            $value = $data[$r][$c]
            if ($c -eq 4 -and $r -gt 0) {
                $d = [datetime]::ParseExact($value, 'yyyy-MM-dd', $null)
                Busy { $ws.Cells.Item($r + 1, 5).Formula = "=DATE($($d.Year),$($d.Month),$($d.Day))" }
                Busy { $ws.Cells.Item($r + 1, 5).NumberFormat = 'm/d/yyyy' }
            } else {
                Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = [string]$value }
            }
        }
    }
    $ps = Busy { $wb.Worksheets.Add([Type]::Missing, $ws) }
    Busy { $ps.Name = 'Pivot' }
    $pc = Busy { $wb.PivotCaches().Create(1, 'Data!R1C1:R14C5', 6) }
    $pt = Busy { $pc.CreatePivotTable('Pivot!R3C1', 'Sales') }
    Layout $pt $rows
    $pt2 = $null
    if ($other) {
        $pt2 = Busy { $pt.PivotCache().CreatePivotTable('Pivot!R3C8', 'Other') }
        Layout $pt2 $other
    }
    return $wb, $pt, $pt2
}
# The label cells of `field` showing one of `items`, as one selection (only
# the field's own: in the compact form its DataRange is the whole column).
function Labels($pt, [string] $field, [string[]] $items) {
    $range = $null
    foreach ($c in (Busy { $pt.PivotFields($field).DataRange }).Cells) {
        if ($items -contains $c.Text -and $c.PivotCell.PivotField.Name -eq $field) {
            if ($range) { $range = $x.Union($range, $c) } else { $range = $c }
        }
    }
    if (-not $range) { throw "no label of $field among $items" }
    return , $range
}
function Done($wb) { Busy { $wb.Close($false) } }
$no = [Type]::Missing
$MonthsYears = [object[]]@($false, $false, $false, $false, $true, $false, $true)

try {
    $wb, $pt, $pt2 = Book @('City') @('Region', 'City')
    Keep $wb 'pivot-shared-plain'
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Keep $wb 'pivot-shared-hand'
    Busy { $pt2.PivotFields('City2').Orientation = 1 }
    Busy { $pt2.PivotFields('City2').Position = 2 }
    Busy { $pt2.PivotFields('City').Orientation = 0 }
    Keep $wb 'pivot-shared-city2'
    Busy { (Labels $pt 'City2' 'Group1').Ungroup() } | Out-Null
    Keep $wb 'pivot-shared-city2-ungrouped'
    Done $wb

    $wb, $pt, $pt2 = Book @('City') @('Region', 'City')
    $twice = Busy { $pt.CalculatedFields().Add('Twice', '=Amount*2') }
    Busy { $pt.AddDataField($twice, 'Sum of Twice', -4157) } | Out-Null
    Keep $wb 'pivot-shared-calc'
    Done $wb

    $wb, $pt, $pt2 = Book @('City') @('Region', 'City')
    Busy { $pt.PivotFields('City').CalculatedItems().Add('Both', '=Lyon+Nice') } | Out-Null
    Keep $wb 'pivot-shared-calcitem'
    Done $wb

    $wb, $pt, $pt2 = Book @('Date') @('Date')
    Keep $wb 'pivot-shared-dates-plain'
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group($true, $true, $no, $MonthsYears) } | Out-Null
    Keep $wb 'pivot-shared-dates'
    Done $wb

    $wb, $pt, $pt2 = Book @('City') @('Units')
    Keep $wb 'pivot-shared-numbers-plain'
    $cell = Busy { $pt2.PivotFields('Units').DataRange.Cells(1) }
    Busy { $cell.Group(0, $true, 5) } | Out-Null
    Keep $wb 'pivot-shared-numbers'
    Done $wb

    # A format naming a field that comes after fields zcel may take away.
    $wb, $pt, $pt2 = Book @('Date') $null
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group($true, $true, $no, $MonthsYears) } | Out-Null
    Busy { $pt.PivotFields('Region').Orientation = 1 }
    Busy { $pt.PivotFields('Region').Position = 1 }
    Busy { (Labels $pt 'Region' 'North', 'South').Group() } | Out-Null
    $ws = Busy { $wb.Worksheets.Item('Pivot') }
    Busy { $ws.Activate() }
    Busy { $pt.PivotSelect('Region2[Group1]', 1, $true) }
    Busy { $x.Selection.Font.Bold = $true }
    Keep $wb 'pivot-format-shifted'
    Done $wb
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
