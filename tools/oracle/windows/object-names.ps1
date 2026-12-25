# Reads what Excel for Windows tells a screen reader of the objects on a
# sheet: the name, the kind in words and the help text of charts of many
# kinds, a picture, a text box, shapes, a group with a group in it and a
# SmartArt graphic, each with its members. zcel says the same
# (crates/zcel/src/workbook/drawings.rs, drawing_access).
#
#   pwsh tools/oracle/windows/object-names.ps1
#
# Excel is shown for this on a desktop of its own, which is on no screen
# (own-desktop.ps1). PowerShell 7 and a desktop Excel.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\own-desktop.ps1"
if (-not (Test-OwnDesktop)) { Invoke-OnOwnDesktop $PSCommandPath; return }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker

function Get-Kids($e) {
    $kid = $walker.GetFirstChild($e)
    while ($null -ne $kid) { $kid; $kid = $walker.GetNextSibling($kid) }
}
function Write-Told($e, [int] $depth) {
    $c = $e.Current
    $type = $c.ControlType.ProgrammaticName -replace 'ControlType\.', ''
    # The cells are not what this is about.
    if ($type -match 'DataItem|Header|ScrollBar') { return }
    '{0}[{1}] "{2}", kind "{3}", help "{4}"' -f ('  ' * $depth), $type, $c.Name, $c.LocalizedControlType, "$($c.HelpText)".Trim()
    # Nor are the many parts of a chart.
    if ($c.LocalizedControlType -like 'chart*') { return }
    if ($depth -lt 6) { foreach ($kid in Get-Kids $e) { Write-Told $kid ($depth + 1) } }
}
function Find-Sheet($root) {
    $any = [System.Windows.Automation.Condition]::TrueCondition
    foreach ($try in 1..20) {
        foreach ($e in $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $any)) {
            $type = $e.Current.ControlType.ProgrammaticName
            if ($e.Current.Name -like 'Sheet *' -and $type -match 'Pane|Custom|Group|Grid') { return $e }
        }
        Start-Sleep -Milliseconds 500
    }
    throw 'the sheet was not found'
}

$picture = "$PSScriptRoot\..\..\..\assets\icon\hicolor\32.png"
$x = Start-OwnExcel -Seconds 300
try {
    Show-OnOwnDesktop $x
    $x.WindowState = -4143
    $x.Width = 1200; $x.Height = 700
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    foreach ($i in 1..5) { $s.Range("A$i").Value2 = [double] $i; $s.Range("B$i").Value2 = [double] (9 - $i) }
    $data = $s.Range('A1:B5')
    # 51 clustered column, 4 line, 65 line with markers, 5 pie, -4169
    # scatter, 15 bubble, 57 clustered bar, 117 treemap, 119 waterfall.
    $n = 0
    foreach ($type in 51, 4, 65, 5, -4169, 15, 57, 117, 119) {
        try {
            $chart = $s.Shapes.AddChart2(-1, $type, 20 + $n * 30, 260, 100, 80)
            $chart.Name = "Chart $type"
            $chart.Chart.SetSourceData($data)
        } catch { "chart ${type}: $($_.Exception.Message)" }
        $n++
    }
    $combo = $s.Shapes.AddChart2(-1, 51, 400, 260, 100, 80)
    $combo.Name = 'Combo'
    $combo.Chart.SetSourceData($data)
    $combo.Chart.SeriesCollection(2).ChartType = 4
    $smart = $s.Shapes.AddSmartArt($x.SmartArtLayouts(1), 20, 100, 200, 120)
    $smart.Name = 'Smart'
    ($s.Shapes.AddPicture([IO.Path]::GetFullPath($picture), 0, -1, 300, 100, 30, 30)).Name = 'Picture'
    $box = $s.Shapes.AddTextbox(1, 340, 100, 50, 30)
    $box.Name = 'Box'
    $box.TextFrame2.TextRange.Text = 'in the box'
    ($s.Shapes.AddShape(1, 400, 100, 40, 30)).Name = 'First'
    $second = $s.Shapes.AddShape(1, 450, 100, 40, 30)
    $second.Name = 'Second'
    $second.AlternativeText = 'the second'
    ($s.Shapes.Range([object[]] @('First', 'Second')).Group()).Name = 'Inner'
    ($s.Shapes.Range([object[]] @('Picture', 'Box', 'Inner')).Group()).Name = 'Outer'
    ($s.Shapes.AddConnector(1, 300, 150, 340, 160)).Name = 'Line'
    $x.ActiveWindow.Zoom = 100
    [void] $s.Range('A1').Select()
    Start-Sleep 3
    Write-Told (Find-Sheet $A::FromHandle([IntPtr] $x.Hwnd)) 0
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
