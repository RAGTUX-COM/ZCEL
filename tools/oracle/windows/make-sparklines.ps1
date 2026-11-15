# Has Excel for Windows make the files that show what its Sparkline tab
# does, driving the tab itself (Group, Ungroup and Clear through
# CommandBars.ExecuteMso, the style gallery through UI Automation), so
# Excel is made visible while it runs:
#
#   pwsh tools/oracle/windows/make-sparklines.ps1 [-Out dir]
#
#   sparkline-groups-src.xlsx      a line group in F1:F2 (markers, red),
#                                  a column group in F4:F5 (high point,
#                                  green) and a win/loss in G7
#   sparkline-grouped.xlsx         F1:G7 grouped with F5 active
#   sparkline-ungrouped.xlsx       then F2:F4 ungrouped
#   sparkline-groups-cleared.xlsx  the source with Clear Selected
#                                  Sparkline Groups on F5
#   sparkline-styles.xlsx          36 groups down column F, the one in
#                                  row n given the gallery's nth style;
#                                  row 1's axis colour set red first
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle.
# `sparkline_groups_come_together_and_apart_as_in_excel` and
# `sparkline_styles_are_the_colours_excel_writes` in
# crates/zcel_io/tests/excel_oracle.rs compare zcel with them.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
$x.Visible = $true
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}

function Find($root, $name, $type) {
    $c = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)),
        (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)))
    $root.FindFirst($TS::Descendants, $c)
}

function Select-Cells($ws, $range, $active) {
    $ws.Range($range).Select()
    $ws.Range($active).Activate()
}

function Run($id) {
    $x.CommandBars.ExecuteMso($id)
    Start-Sleep -Milliseconds 500
}

# The three groups of the source, numbers in A1:E8.
function Fill($ws) {
    for ($r = 1; $r -le 8; $r++) {
        for ($c = 1; $c -le 5; $c++) { $ws.Cells.Item($r, $c).Value2 = ($r * 3 + $c * 7) % 11 - 3 }
    }
    $null = $ws.Range("F1:F2").SparklineGroups.Add(1, "A1:E2")
    $null = $ws.Range("F4:F5").SparklineGroups.Add(2, "A4:E5")
    $null = $ws.Range("G7").SparklineGroups.Add(3, "A7:E7")
    $lines = $ws.Range("F1").SparklineGroups.Item(1)
    $lines.Points.Markers.Visible = $true
    $lines.SeriesColor.Color = 255
    $columns = $ws.Range("F4").SparklineGroups.Item(1)
    $columns.Points.Highpoint.Visible = $true
    $columns.SeriesColor.Color = 65280
}

$wb = $x.Workbooks.Add()
$ws = $wb.Worksheets.Item(1)
$ws.Activate()
Fill $ws
$wb.SaveCopyAs("$Out\sparkline-groups-src.xlsx")
Select-Cells $ws "F1:G7" "F5"
Run 'SparklinesGroupSelected'
$wb.SaveCopyAs("$Out\sparkline-grouped.xlsx")
Select-Cells $ws "F2:F4" "F2"
Run 'SparklinesUngroupSelected'
$wb.SaveCopyAs("$Out\sparkline-ungrouped.xlsx")
$ws.Cells.SparklineGroups.Clear()
Fill $ws
Select-Cells $ws "F5" "F5"
Run 'SparklineClearSelectedGroups'
$wb.SaveCopyAs("$Out\sparkline-groups-cleared.xlsx")
$wb.Close($false)

# The gallery: each row's group picked out and given one style.
$wb = $x.Workbooks.Add()
$ws = $wb.Worksheets.Item(1)
$ws.Activate()
for ($r = 1; $r -le 36; $r++) {
    for ($c = 1; $c -le 5; $c++) { $ws.Cells.Item($r, $c).Value2 = ($r + $c * 5) % 7 - 2 }
    $null = $ws.Range("F$r").SparklineGroups.Add(1, "A${r}:E${r}")
}
$ws.Range("F1").SparklineGroups.Item(1).Axes.Horizontal.Axis.Color.Color = 255
$ws.Range("F1").Select()
Start-Sleep 2
$root = $A::FromHandle([IntPtr]$x.Hwnd)
$tab = Find $root 'Sparkline' $CT::TabItem
$tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
Start-Sleep 2
$grid = Find $root 'Sparkline Style' $CT::DataGrid
$names = @($grid.FindAll($TS::Children,
        (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $CT::ListItem))) |
    ForEach-Object { $_.Current.Name })
if ($names.Count -ne 36) { throw "the gallery has $($names.Count) styles" }
for ($r = 1; $r -le 36; $r++) {
    $ws.Range("F$r").Select()
    Start-Sleep -Milliseconds 300
    $item = Find $root $names[$r - 1] $CT::ListItem
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Milliseconds 500
}
# Each style's name beside it, once the gallery is done with.
$ws.Range("A40").Select()
for ($r = 1; $r -le 36; $r++) { $ws.Range("H$r").Value2 = [string]$names[$r - 1] }
$wb.SaveAs("$Out\sparkline-styles.xlsx", 51)
$wb.Close($false)
$x.Quit()
"sparkline-groups-src.xlsx sparkline-grouped.xlsx sparkline-ungrouped.xlsx sparkline-groups-cleared.xlsx sparkline-styles.xlsx"
