# What Excel's Apply Names makes of formulas: `Range.ApplyNames` run over
# COM on many formulas, names and options.
#
#     pwsh tools/oracle/windows/apply-names.ps1
#
# reads tools/oracle/windows/apply-names-cases.txt and writes
# crates/zcel_core/tests/oracle/apply-names.txt, whose lines are
#   <names defined> | <cell=formula ...> | <range> | <names applied> | <options> => <cell=formula ...>
# with these options:
#   i  ignore relative/absolute       u  use row and column names
#   c  omit the column name           r  omit the row name
#   k  column before row              a  append the names made last
# `*` applies every name (all are given by name: with none given Excel takes
# one only), and `refused` stands for the error Excel raises,
# which is its message that no reference was found. Excel stays hidden, and
# only the Excel started here is closed.
param(
    [string] $Cases = "$PSScriptRoot\apply-names-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\apply-names.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

$x = Start-OwnExcel -Seconds 900
try {
    $book = $x.Workbooks.Add()
    while ($book.Worksheets.Count -lt 2) { [void] $book.Worksheets.Add([Type]::Missing, $book.Worksheets($book.Worksheets.Count)) }
    $book.Worksheets(1).Name = 'Sheet1'
    $book.Worksheets(2).Name = 'Data'
    $s = $book.Worksheets(1)
    $lines = @("# Written by tools/oracle/windows/apply-names.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($line in [IO.File]::ReadAllLines($Cases)) {
        if (-not $line.Trim() -or $line.StartsWith('#')) { continue }
        $names, $cells, $range, $apply, $options = $line -split ' \| '
        try {
        [void] $s.Cells.Clear()
        for ($i = $book.Names.Count; $i -ge 1; $i--) {
            # Excel keeps hidden names of its own for new functions.
            $n = $book.Names.Item($i)
            if (-not $n.Name.StartsWith('_xl')) { [void] $n.Delete() }
        }
        $s.Activate()
        [void] $s.Range('A1').Select()
        foreach ($pair in ($names -split '; ')) {
            $name, $to = $pair -split '=', 2
            if ($name.Contains('!')) {
                $sheet, $name = $name -split '!', 2
                [void] $book.Worksheets($sheet).Names.Add($name, "=$to")
            } else { [void] $book.Names.Add($name, "=$to") }
        }
        $at = @()
        foreach ($pair in ($cells -split '; ')) {
            $cell, $input = $pair -split '=', 2
            $s.Range($cell).Formula2 = "=$input"
            $at += $cell
        }
        } catch { Write-Warning "could not set up: $line ($($_.Exception.Message))"; continue }
        $o = "$options".Trim()
        $list = if ($apply -eq '*') { [object[]] @($names -split '; ' | ForEach-Object { (($_ -split '=', 2)[0] -split '!')[-1] }) } else { [object[]] @($apply -split ' ') }
        $order = if ($o.Contains('k')) { 2 } else { 1 }
        try {
            [void] $s.Range($range).ApplyNames($list, $o.Contains('i'), $o.Contains('u'), $o.Contains('c'), $o.Contains('r'), $order, $o.Contains('a'))
            $result = ($at | ForEach-Object { $_ + $s.Range($_).Formula2 }) -join '; '
        } catch { $result = 'refused' }
        $lines += "$line => $result"
        if ($lines.Count % 50 -eq 0) { [IO.File]::WriteAllLines($Out, $lines); "$($lines.Count) cases" }
    }
    $book.Saved = $true
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
