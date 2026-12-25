# What Excel does to several areas selected at once: for each command and
# each selection below, a sheet whose A1:D6 holds 11..64 (the row, then
# the column) has the areas selected and the command run on
# `Application.Selection` over COM.
#
#     pwsh tools/oracle/windows/multi-areas.ps1
#
# writes crates/zcel_core/tests/oracle/multi-areas.txt, one line a case:
#   command | selection => A1=11 B1=12 ... [| merged A2 A3] [| hidden 2 3]
# (the formulas of A1:H10 afterwards, with the merged cells and hidden
# rows when the command makes any), or `=> refused` where Excel raises an
# error. `crates/zcel/src/state/areas.rs` runs the same commands in
# zcel and compares. A fill Excel's object model has no source for (one
# column filled right from column A, which the keyboard's Ctrl+R fills
# from the column before) is left out. It needs a desktop Excel, which
# stays hidden, and it closes only the Excel it started.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\multi-areas.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

$shiftUp = -4162; $shiftLeft = -4159; $shiftDown = -4121; $shiftRight = -4161
$commands = [ordered] @{
    'copy-paste-f1'   = { param($s, $r) $r.Copy() | Out-Null; $s.Paste($s.Range('F1')) }
    'cut'             = { param($s, $r) $r.Cut() | Out-Null }
    'clear-contents'  = { param($s, $r) $r.ClearContents() | Out-Null }
    'delete-up'       = { param($s, $r) $r.Delete($shiftUp) | Out-Null }
    'delete-left'     = { param($s, $r) $r.Delete($shiftLeft) | Out-Null }
    'insert-down'     = { param($s, $r) $r.Insert($shiftDown) | Out-Null }
    'insert-right'    = { param($s, $r) $r.Insert($shiftRight) | Out-Null }
    'delete-rows'     = { param($s, $r) $r.EntireRow.Delete() | Out-Null }
    'insert-rows'     = { param($s, $r) $r.EntireRow.Insert() | Out-Null }
    'delete-columns'  = { param($s, $r) $r.EntireColumn.Delete() | Out-Null }
    'insert-columns'  = { param($s, $r) $r.EntireColumn.Insert() | Out-Null }
    'merge'           = { param($s, $r) $r.Merge() | Out-Null }
    'merge-across'    = { param($s, $r) $r.Merge($true) | Out-Null }
    'fill-down'       = { param($s, $r) $r.FillDown() | Out-Null }
    'fill-right'      = { param($s, $r) $r.FillRight() | Out-Null }
    'fill-up'         = { param($s, $r) $r.FillUp() | Out-Null }
    'fill-left'       = { param($s, $r) $r.FillLeft() | Out-Null }
    'series'          = { param($s, $r) $r.DataSeries() | Out-Null }
    'enter-all'       = { param($s, $r) $r.Formula = '=ROW()' }
    'paste-cell-onto' = { param($s, $r) $s.Range('D1').Copy() | Out-Null; $s.Paste() }
    'paste-2x1-onto'  = { param($s, $r) $s.Range('D1:D2').Copy() | Out-Null; $s.Paste() }
    'hide-rows'       = { param($s, $r) $r.EntireRow.Hidden = $true }
    'sort'            = { param($s, $r) $r.Sort($s.Range('A2'), 2) | Out-Null }
    'filter'          = { param($s, $r) $r.AutoFilter() | Out-Null }
    'table'           = { param($s, $r) $s.ListObjects.Add(1, $r, $null, 1) | Out-Null }
    'remove-duplicates' = { param($s, $r) $r.RemoveDuplicates(1) | Out-Null }
    'text-to-columns' = { param($s, $r) $r.TextToColumns() | Out-Null }
    'subtotal'        = { param($s, $r) $r.Subtotal(1, -4157, @(1)) | Out-Null }
    'group'           = { param($s, $r) $r.Rows.Group() | Out-Null }
}
$general = 'A2:A3,C2:C3', 'A2:A3,C4:D6', 'A2:B2,A4:B4', 'A2:A3,C3:C4', 'A2:B3,B3:C4'
$selections = @{
    'copy-paste-f1'  = $general + 'A1,C1,A3,C3', 'A1:A2,C1:C2,A4,C4', 'A1,C1,A3', 'A1:B2,D1:D2', 'A1:B1,A3:C3', 'A:A,C:C'
    'fill-down'      = $general + 'A4:B4,A2:B2', 'A2:B2,C4:D4', 'A2:B2,A4:C4', 'A2:B2,A4:B5', 'A2:B2,A4:B4,A6:B6', 'A3,A5', 'B2,D2'
    'fill-right'     = $general + 'C2:C3,A2:A3', 'B2,D2', 'A2:B2,A4:C4', 'B2:B3,D2:D3'
    'fill-up'        = $general + 'A2:B2,A4:B5', 'A2:B2,A4:B4,A6:B6', 'A3,A5', 'B2,D2'
    'fill-left'      = $general + 'A2:A3,C2:C3,D2:D3', 'A2,C2', 'A2:B2,A4:C4'
    'paste-2x1-onto' = 'A2:A3,C2:C3', 'A2:A3,C4:D6', 'A2:A5,C2:C3', 'A2:A3,C2', 'A2:A3,C3:C4'
    'merge-across'   = 'A2:A3,C2:C3', 'A2:C2,A4:C4', 'A2:B3,C4:D5'
    'series'         = 'A2:A3,C2:C3', 'A2:A4,C4:D6'
    'hide-rows'      = 'A2:A3,C2:C3', 'A2:A3,C5'
}
$refusing = 'cut', 'sort', 'filter', 'table', 'remove-duplicates', 'text-to-columns', 'subtotal', 'group'

$x = Start-OwnExcel -Seconds 600
try {
    # The copies and cuts of the commands go through the clipboard.
    Save-Clipboard
    $book = $x.Workbooks.Add()
    $lines = @('# Written by tools/oracle/windows/multi-areas.ps1 from Excel; do not edit.')
    foreach ($name in $commands.Keys) {
        $cases = if ($selections.ContainsKey($name)) { $selections[$name] }
                 elseif ($refusing -contains $name) { , 'A2:A3,C2:C3' }
                 else { $general }
        foreach ($selection in $cases) {
            $s = $book.Worksheets.Add()
            for ($r = 1; $r -le 6; $r++) { for ($c = 1; $c -le 4; $c++) { $s.Cells($r, $c).Value2 = $r * 10 + $c } }
            $s.Activate()
            $skip = $false
            try {
                $s.Range($selection).Select() | Out-Null
                & $commands[$name] $s $x.Selection
                $got = @(); $merged = @()
                foreach ($cell in $s.Range('A1:H10').Cells) {
                    $formula = $cell.Formula
                    if ($formula -ne '') { $got += ($cell.Address($false, $false) + '=' + $formula) }
                    if ($cell.MergeCells) { $merged += $cell.Address($false, $false) }
                }
                $hidden = @(1..10 | Where-Object { $s.Rows($_).Hidden })
                $result = $got -join ' '
                if ($merged.Count) { $result += ' | merged ' + ($merged -join ' ') }
                if ($hidden.Count) { $result += ' | hidden ' + ($hidden -join ' ') }
            } catch {
                $skip = $_.Exception.Message -match 'Unable to get the Fill'
                $result = 'refused'
            }
            if (-not $skip) { $lines += "$name | $selection => $result" }
            $book.Saved = $true
            $x.CutCopyMode = 0
            $s.Delete()
        }
    }
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
