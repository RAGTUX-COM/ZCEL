# Reads the names Excel for Windows gives the parts of charts of each kind
# in the Chart Elements box of the Chart Format tab, which
# crates/zcel_core/src/chart/parts.rs names them by:
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script <full path of this script> -Log <full path of what it says> -Seconds 600
#
# Each part is selected through the object model and the box read through
# UI Automation. The ribbon is not there in a hidden Excel, so this one is
# shown, on the private desktop rundesk.ps1 makes, and the script refuses to
# run elsewhere. A line reads what was selected, then what the box says. PowerShell 7 and a desktop Excel.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]
function Find($root, [string] $name, $type) {
    $c = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)),
        (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)))
    $root.FindFirst($Scope::Descendants, $c)
}
$excel = Start-OwnExcel -Seconds 560 -PrivateDesktop
try {
    Show-OwnExcel $excel
    try { $excel.WindowState = -4143; $excel.Left = -4000; $excel.Top = 50; $excel.Width = 1200; $excel.Height = 700 } catch { "no move: $_" }
    $book = $excel.Workbooks.Add()
    $sheet = $book.Sheets(1)
    $rows = 'Month North South West', 'Jan 10 30 12', 'Feb 40 25 18', 'Mar 25 15 30', 'Apr 35 20 24'
    for ($r = 0; $r -lt $rows.Count; $r++) {
        $cells = $rows[$r].Split(' ')
        for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
    }
    $root = $A::FromHandle([IntPtr] $excel.Hwnd)
    $script:box = $null
    function Name-Now {
        if (-not $script:box) {
            $tab = Find $root 'Format' ([System.Windows.Automation.ControlType]::TabItem)
            if ($tab) { $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep -Milliseconds 600 }
            $script:box = Find $root 'Chart Elements' ([System.Windows.Automation.ControlType]::ComboBox)
            if (-not $script:box) { return '<no box>' }
        }
        try { $script:box.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value } catch { $script:box = $null; '<lost>' }
    }
    function Say($what, [scriptblock] $select) {
        try { $null = & $select; Start-Sleep -Milliseconds 450; "{0,-28} {1}" -f $what, (Name-Now) } catch { "{0,-28} ! {1}" -f $what, $_.Exception.Message }
    }
    function Walk($label, $range, $type, [scriptblock] $prepare) {
        "== $label"
        $null = $sheet.Range($range).Select()
        $shape = $sheet.Shapes.AddChart2(-1, $type)
        $chart = $shape.Chart
        if ($prepare) { $null = & $prepare $chart }
        $null = $shape.OLEFormat.Object.Activate()
        $script:box = $null
        Say 'ChartArea' { $chart.ChartArea.Select() }
        Say 'PlotArea' { $chart.PlotArea.Select() }
        if ($chart.HasTitle) { Say 'Title' { $chart.ChartTitle.Select() } }
        if ($chart.HasLegend) {
            Say 'Legend' { $chart.Legend.Select() }
            Say 'LegendEntry1' { $chart.Legend.LegendEntries(1).Select() }
            Say 'LegendKey1' { $chart.Legend.LegendEntries(1).LegendKey.Select() }
        }
        foreach ($t in 1, 2, 3) { foreach ($g in 1, 2) {
            $has = $false; try { $has = $chart.HasAxis($t, $g) } catch {}
            if ($has) {
                $ax = $chart.Axes($t, $g)
                Say "Axis $t/$g" { $ax.Select() }
                if ($ax.HasTitle) { Say "AxisTitle $t/$g" { $ax.AxisTitle.Select() } }
                if ($ax.HasMajorGridlines) { Say "Major $t/$g" { $ax.MajorGridlines.Select() } }
                if ($ax.HasMinorGridlines) { Say "Minor $t/$g" { $ax.MinorGridlines.Select() } }
                try { if ($ax.HasDisplayUnitLabel) { Say "DispUnit $t/$g" { $ax.DisplayUnitLabel.Select() } } } catch {}
            }
        } }
        $n = $chart.FullSeriesCollection().Count
        for ($i = 1; $i -le [Math]::Min($n, 2); $i++) {
            $s = $chart.FullSeriesCollection($i)
            Say "Series $i" { $s.Select() }
            Say "Series $i Point 2" { $s.Points(2).Select() }
            if ($s.HasDataLabels) {
                Say "Series $i Labels" { $s.DataLabels().Select() }
                Say "Series $i Label 2" { $s.Points(2).DataLabel.Select() }
            }
            if ($s.HasErrorBars) { Say "Series $i ErrorBars" { $s.ErrorBars.Select() } }
            for ($k = 1; $k -le $s.Trendlines().Count; $k++) {
                Say "Series $i Trend $k" { $s.Trendlines($k).Select() }
                if ($s.Trendlines($k).DisplayEquation) { Say "Series $i Trend $k Label" { $s.Trendlines($k).DataLabel.Select() } }
            }
            try { if ($s.HasLeaderLines) { Say "Series $i Leaders" { $s.LeaderLines.Select() } } } catch {}
        }
        if ($chart.HasDataTable) { Say 'DataTable' { $chart.DataTable.Select() } }
        foreach ($g in 1..$chart.ChartGroups().Count) {
            $cg = $chart.ChartGroups($g)
            try { if ($cg.HasDropLines) { Say "DropLines $g" { $cg.DropLines.Select() } } } catch {}
            try { if ($cg.HasHiLoLines) { Say "HiLo $g" { $cg.HiLoLines.Select() } } } catch {}
            try { if ($cg.HasUpDownBars) { Say "Up $g" { $cg.UpBars.Select() }; Say "Down $g" { $cg.DownBars.Select() } } } catch {}
            try { if ($cg.HasSeriesLines) { Say "SeriesLines $g" { $cg.SeriesLines.Select() } } } catch {}
        }
        try { Say 'Walls' { $chart.Walls.Select() }; Say 'Floor' { $chart.Floor.Select() }; Say 'BackWall' { $chart.BackWall.Select() }; Say 'SideWall' { $chart.SideWall.Select() } } catch {}
        $null = $sheet.Range('H1').Select()
    }
    Walk 'column, everything' 'A1:D5' 51 { param($c)
        $c.HasTitle = $true
        foreach ($e in 301, 309, 331, 333, 334, 201, 701) { $c.SetElement($e) }
        $null = $c.FullSeriesCollection(1).Trendlines().Add()
        $c.FullSeriesCollection(1).Trendlines(1).DisplayEquation = $true
        $null = $c.FullSeriesCollection(1).Trendlines().Add(3)
        $c.SetElement(501)
    }
    Walk 'bar' 'A1:D5' 57 { param($c) $c.SetElement(301); $c.SetElement(309); $c.SetElement(334) }
    Walk 'stacked bar' 'A1:D5' 58 { param($c) $c.ChartGroups(1).HasSeriesLines = $true }
    Walk 'line' 'A1:D5' 4 { param($c) $c.SetElement(801); $c.SetElement(802); $c.SetElement(901) }
    Walk 'pie' 'A1:B5' 5 { param($c) $c.SetElement(205) }
    Walk 'doughnut' 'A1:C5' -4120 $null
    Walk 'scatter' 'B1:C5' -4169 { param($c) $c.SetElement(301); $c.SetElement(309); $c.SetElement(703); $c.SetElement(601) }
    Walk 'bubble' 'B1:D5' 15 $null
    Walk 'radar' 'A1:D5' -4151 $null
    Walk 'area' 'A1:D5' 1 { param($c) $c.SetElement(801) }
    Walk 'combo secondary' 'A1:C5' 51 { param($c)
        $c.FullSeriesCollection(2).ChartType = 4; $c.FullSeriesCollection(2).AxisGroup = 2
        $c.SetElement(359); $c.SetElement(313); $c.SetElement(321); $c.SetElement(339)
    }
    Walk '3-D column' 'A1:D5' -4100 $null
    Walk '3-D clustered column' 'A1:D5' 54 $null
    Walk '3-D pie' 'A1:B5' -4102 $null
    Walk 'surface' 'A1:D5' 83 $null
    Walk 'stock' 'B1:D5' 88 $null
} finally { Stop-OwnExcel $excel }
