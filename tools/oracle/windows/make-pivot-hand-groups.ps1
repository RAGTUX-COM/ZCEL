# Has Excel for Windows group the items of a pivot field by hand, the way
# Group Selection does (Range.Group on the label cells selected), and save
# each state, refreshed:
#
#   pwsh tools/oracle/windows/make-pivot-hand-groups.ps1 [-Out dir]
#
#   pivot-hand-one.xlsx        Lyon and Nice grouped: "City2" with "Group1"
#   pivot-hand-two.xlsx        then Oslo and Bern: "Group2" in the same field
#   pivot-hand-rename.xlsx     then "Coast" typed over the label "Group1"
#   pivot-hand-third.xlsx      then Kiel and Riga grouped: the name it takes
#   pivot-hand-ungroup.xlsx    two groups, the first ungrouped
#   pivot-hand-ungroup-all.xlsx  both ungrouped: the field goes
#   pivot-hand-partial.xlsx    a group of three, then an item of it grouped
#                              with one outside: the group comes apart
#   pivot-hand-again.xlsx      two groups grouped together: "City3"
#   pivot-hand-cols.xlsx       items grouped across the top, under a row
#                              field
#   pivot-hand-inner.xlsx      items of an inner row field grouped
#   pivot-hand-levels.xlsx     Lyon and Nice grouped, then Group1 and Kiel
#                              in "City3"
#   pivot-hand-levels-apart.xlsx    then Lyon and Oslo: a group of City2,
#                              City3 left as it was
#   pivot-hand-levels-singles.xlsx  Kiel and Oslo of City2 instead, each a
#                              city on its own: a group of City2
#   pivot-hand-dates.xlsx      dates by months from a start to an end typed
#                              in the dialog (Starting at, Ending at)
#   pivot-hand-numbers.xlsx    numbers from 0 by 5, the end the data's own
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` in crates/zcel_io/tests/excel_oracle.rs
# refreshes each table again in zcel and compares every cell, and
# `groups_made_by_hand_are_saved_as_excel_saves_them` makes the same
# groups in zcel and compares what is saved. What else Excel does was
# found the same way and is recorded in the tests of
# crates/zcel_core/src/book/pivot_hand.rs: one label is "Cannot group
# that selection."; a group label and an item beside it make a group in
# a field above; under three fields the group goes into the field above
# the labels', the fields higher up left as they were, and labels of
# several fields where the highest is an item on its own cannot be
# grouped; Ungroup on an item that is in a group takes every group
# of the field, on one that is in none it does nothing.
#
# The files carry the name of the account that ran Excel: scrub them with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace HandGroups -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$x.Visible = $false
$x.DisplayAlerts = $false
$ExcelPid = [uint32]0
[HandGroups.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null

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
# Saves a copy of the book as it stands, so one book goes through several
# states.
function Keep($wb, $pt, [string] $name) {
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $wb.SaveCopyAs("$Out\pivot-hand-$name.xlsx") }
    "pivot-hand-$name.xlsx: $(Busy { $pt.TableRange2.Address() })"
}
function Book($rows, $cols) {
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
    $n = 1
    foreach ($f in $rows) { Busy { $pt.PivotFields($f).Orientation = 1 }; Busy { $pt.PivotFields($f).Position = $n }; $n++ }
    foreach ($f in $cols) { Busy { $pt.PivotFields($f).Orientation = 2 } }
    Busy { $pt.AddDataField($pt.PivotFields('Amount'), 'Sum of Amount', -4157) } | Out-Null
    return $wb, $pt
}
# The label cells of `field` showing one of `items`, as one selection. In
# the compact form a field's DataRange is the whole column of labels, an
# item left on its own showing its name at every level above: only the
# field's own cells are taken.
function Labels($pt, [string] $field, [string[]] $items) {
    $range = $null
    foreach ($c in (Busy { $pt.PivotFields($field).DataRange }).Cells) {
        if ($items -contains $c.Text -and $c.PivotCell.PivotField.Name -eq $field) {
            # Assigned outright: an `if` used as a value would hand the
            # range back cell by cell.
            if ($range) { $range = $x.Union($range, $c) } else { $range = $c }
        }
    }
    if (-not $range) { throw "no label of $field among $items" }
    # Wrapped, or PowerShell would hand back its cells one by one.
    return , $range
}
function Done($wb) { Busy { $wb.Close($false) } }

try {
    # One group, a second, a rename, a third.
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Keep $wb $pt 'one'
    Busy { (Labels $pt 'City' 'Oslo', 'Bern').Group() } | Out-Null
    Keep $wb $pt 'two'
    # Typed over the label.
    Busy { (Labels $pt 'City2' 'Group1').Value2 = 'Coast' }
    Keep $wb $pt 'rename'
    Busy { (Labels $pt 'City' 'Kiel', 'Riga').Group() } | Out-Null
    Keep $wb $pt 'third'
    Done $wb

    # Two groups, one ungrouped, then the other.
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Busy { (Labels $pt 'City' 'Oslo', 'Bern').Group() } | Out-Null
    Busy { (Labels $pt 'City2' 'Group1').Ungroup() } | Out-Null
    Keep $wb $pt 'ungroup'
    Busy { (Labels $pt 'City2' 'Group2').Ungroup() } | Out-Null
    Keep $wb $pt 'ungroup-all'
    Done $wb

    # A group of three, then one of its items grouped with one outside
    # it: the group comes apart.
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice', 'Kiel').Group() } | Out-Null
    Busy { (Labels $pt 'City' 'Nice', 'Oslo').Group() } | Out-Null
    Keep $wb $pt 'partial'
    Done $wb

    # Groups grouped again.
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Busy { (Labels $pt 'City' 'Oslo', 'Bern').Group() } | Out-Null
    Busy { (Labels $pt 'City2' 'Group1', 'Group2').Group() } | Out-Null
    Keep $wb $pt 'again'
    Done $wb

    # Under three fields: City2 with Group1 (Lyon, Nice), City3 with
    # Group2 (Group1, Kiel). Then cities go into a group of City2, the
    # group one was in coming apart, City3 left as it was; labels of City2
    # that are each a city on its own go into a group of City2 too.
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Busy { (Labels $pt 'City2' 'Group1', 'Kiel').Group() } | Out-Null
    Keep $wb $pt 'levels'
    Busy { (Labels $pt 'City' 'Lyon', 'Oslo').Group() } | Out-Null
    Keep $wb $pt 'levels-apart'
    Done $wb
    $wb, $pt = Book @('City') @()
    Busy { (Labels $pt 'City' 'Lyon', 'Nice').Group() } | Out-Null
    Busy { (Labels $pt 'City2' 'Group1', 'Kiel').Group() } | Out-Null
    Busy { (Labels $pt 'City2' 'Kiel', 'Oslo').Group() } | Out-Null
    Keep $wb $pt 'levels-singles'
    Done $wb

    # Across the top, under a row field.
    $wb, $pt = Book @('Region') @('City')
    Busy { (Labels $pt 'City' 'Bern', 'Riga').Group() } | Out-Null
    Keep $wb $pt 'cols'
    Done $wb

    # An inner row field.
    $wb, $pt = Book @('Region', 'City') @()
    Busy { (Labels $pt 'City' 'Oslo', 'Kiel').Group() } | Out-Null
    Keep $wb $pt 'inner'
    Done $wb

    # The Grouping dialog's Starting at, Ending at and By.
    $no = [Type]::Missing
    $wb, $pt = Book @('Date') @()
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group([datetime]'2024-03-01', [datetime]'2025-06-30', $no, [object[]]@($false, $false, $false, $false, $true, $false, $true)) } | Out-Null
    Keep $wb $pt 'dates'
    Done $wb
    $wb, $pt = Book @('Units') @()
    $cell = Busy { $pt.PivotFields('Units').DataRange.Cells(1) }
    Busy { $cell.Group(0, $true, 5) } | Out-Null
    Keep $wb $pt 'numbers'
    Done $wb
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
