# Has Excel for Windows save form controls as an .xls, and what it reads of
# that as NAME.xls.xlsx, for crates/zcel_io/tests/fixtures/twins:
#   controls  each kind in each of its states (those of
#             fixtures/excel-oracle/form-controls.xlsx), and on a second
#             sheet some that run a macro there is none of, here and in
#             another workbook, one with cells of the other sheet, lists
#             with lines of their own, two in a group, one hidden, one with
#             text to stand for it, and a shape and a picture of a chart
#             that run a macro
# No macro is run and there is none in the workbooks. Run scrub.py and
# check before committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\twins")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$from = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle\form-controls.xlsx")
$excel = Start-OwnExcel -Seconds 300 -PrivateDesktop
try {
    $excel.AutomationSecurity = 3
    $w = $excel.Workbooks.Open($from, 0, $true)
    $s = $w.Sheets.Add([Type]::Missing, $w.Sheets($w.Sheets.Count)); $s.Name = 'More'
    foreach ($i in 1..5) { $s.Cells($i, 1).Value2 = "line $i" }
    $add = { param($kind, $x, $y, $wide, $high, $name) $c = $s.Shapes.AddFormControl($kind, $x, $y, $wide, $high); $c.Name = $name; $c }
    (& $add 0 200 20 90 24 'Own').OnAction = 'say_hello'
    (& $add 0 200 60 90 24 'Module').OnAction = 'Module1.say_hello'
    (& $add 0 200 100 90 24 'Elsewhere').OnAction = "'C:\oracle\Other.xls'!Foo"
    $c = & $add 1 200 140 90 24 'Box'; $c.OnAction = 'say_hello'; $c.ControlFormat.LinkedCell = '$H$1'; $c.ControlFormat.Value = 1
    $c = & $add 6 320 20 90 60 'Listed'; foreach ($i in 'one', 'two', "$([char]0x0436) three") { $c.ControlFormat.AddItem($i) }; $c.ControlFormat.Value = 2; $c.OnAction = 'say_hello'
    $c = & $add 6 320 100 90 60 'Several'; foreach ($i in 'a', 'b', 'c') { $c.ControlFormat.AddItem($i) }; $c.ControlFormat.MultiSelect = 2
    $c = & $add 2 320 180 90 18 'Dropped'; $c.ControlFormat.LinkedCell = 'Controls!$K$20'; $c.ControlFormat.ListFillRange = 'Controls!$Z$1:$Z$10'; $c.ControlFormat.Value = 4
    $c = & $add 1 320 220 90 18 'Hidden box'; $c.Visible = 0; $c.AlternativeText = 'what it is'
    $c = $s.Shapes.AddShape(1, 200, 180, 90, 24); $c.Name = 'A shape'; $c.OnAction = 'say_hello'
    $c = $s.Shapes.AddChart2(-1, 51, 200, 260, 200, 100); $c.Name = 'A chart'; $c.OnAction = 'say_hello'
    $c.Chart.SetSourceData($s.Range('A1:A5'))
    $g = $s.Shapes.Range(@('Own', 'Module')).Group(); $g.Name = 'A group'
    $w.Sheets(1).Activate()
    $w.CheckCompatibility = $false
    $w.RemovePersonalInformation = $true
    $old = Join-Path $Out 'controls.xls'
    if (Test-Path $old) { Remove-Item $old }
    $w.SaveAs($old, 56)
    $w.Close($false)
    $w = $excel.Workbooks.Open($old, 0, $true)
    $w.RemovePersonalInformation = $true
    $new = "$old.xlsx"
    if (Test-Path $new) { Remove-Item $new }
    $w.SaveAs($new, 51)
    $w.Close($false)
} finally { Stop-OwnExcel $excel }
