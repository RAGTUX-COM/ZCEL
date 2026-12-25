# Reads what the Format pane of Excel for Windows holds for each part of a
# chart: its title, its option lists and pages, the sections of each page
# and the controls of each section, in order, with their values:
#
#   pwsh tools/oracle/windows/chart-format-pane.ps1 [-Only 'Legend,Title']
#
# Each part is selected through the object model, the pane opened by the
# ribbon's own command (Format Selection), and read through UI Automation.
# There is no pane in a hidden Excel, so this one is shown, moved off the
# screen first; it takes no keys and no clicks. PowerShell 7 and a desktop
# Excel. crates/zcel/src/state/format_object/chart_part.rs has what this read.
param([string] $Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$T = [System.Windows.Automation.ControlType]
$Scope = [System.Windows.Automation.TreeScope]
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
function Pattern($e, $p) { $o = $null; if ($e.TryGetCurrentPattern($p::Pattern, [ref] $o)) { $o } }
function Say-Tree($e, [int] $depth) {
    $kid = $walker.GetFirstChild($e)
    while ($kid) {
        $c = $kid.Current
        $type = $c.ControlType.ProgrammaticName -replace 'ControlType.', ''
        $said = @()
        $v = Pattern $kid ([System.Windows.Automation.ValuePattern]); if ($v) { $said += "= '$($v.Current.Value)'" }
        $s = Pattern $kid ([System.Windows.Automation.SelectionItemPattern]); if ($s) { $said += "selected $($s.Current.IsSelected)" }
        $g = Pattern $kid ([System.Windows.Automation.TogglePattern]); if ($g) { $said += "$($g.Current.ToggleState)" }
        if (-not $c.IsEnabled) { $said += 'disabled' }
        $skip = $type -in 'Thumb', 'Image', 'Separator', 'ScrollBar' -or ($type -in 'Pane', 'Custom', 'Group' -and -not $c.Name)
        if (-not $skip) { '{0}{1} "{2}" {3}' -f ('  ' * $depth), $type, $c.Name, ($said -join ' ') }
        if ($type -notin 'ScrollBar', 'ComboBox', 'Spinner', 'Edit') { Say-Tree $kid ($depth + [int](-not $skip)) }
        $kid = $walker.GetNextSibling($kid)
    }
}
function Expand-All($pane) {
    # Sections are opened one after another; opening one may show others.
    for ($n = 0; $n -lt 3; $n++) {
        $any = $false
        $all = $pane.FindAll($Scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($e in $all) {
            try {
                if ($e.Current.ControlType -in $T::ComboBox, $T::SplitButton, $T::MenuItem) { continue }
                if ($e.Current.Name -match 'color|Task Pane|Dash|Cap|Join|Compound|Preset|Pattern|Texture') { continue }
                # A section's heading is a button that is pressed while it
                # is open.
                if ($e.Current.ControlType -eq $T::Button -and $walker.GetParent($e).Current.Name -eq $e.Current.Name -and $e.Current.Name) {
                    $press = Pattern $e ([System.Windows.Automation.TogglePattern])
                    if ($press -and $press.Current.ToggleState -eq 'Off') { $press.Toggle(); $any = $true; Start-Sleep -Milliseconds 250 }
                    continue
                }
                $x = Pattern $e ([System.Windows.Automation.ExpandCollapsePattern])
                if ($x -and $x.Current.ExpandCollapseState -eq 'Collapsed') { $x.Expand(); $any = $true; Start-Sleep -Milliseconds 150 }
            } catch {}
        }
        if (-not $any) { break }
    }
}
$excel = Start-OwnExcel -Seconds 540
try {
    $excel.WindowState = -4143
    $place = $excel.Left, $excel.Top, $excel.Width, $excel.Height
    $excel.Left = -4000; $excel.Top = 50; $excel.Width = 1200; $excel.Height = 900
    if ($excel.Left -gt -3000) { throw 'the window did not go off the screen' }
    $excel.Visible = $true
    $book = $excel.Workbooks.Add()
    $sheet = $book.Sheets(1)
    $rows = 'Month North South', 'Jan 10 30', 'Feb 40 25', 'Mar 25 15'
    for ($r = 0; $r -lt $rows.Count; $r++) {
        $cells = $rows[$r].Split(' ')
        for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
    }
    $root = $A::FromHandle([IntPtr] $excel.Hwnd)
    function Pane {
        $all = $root.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ClassNameProperty, 'NetUIHWNDElement')))
        $all += @($root.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ClassNameProperty, 'MsoCommandBar'))))
        foreach ($e in $all) { if ($e.Current.Name -like 'Format *') { return $e } }
    }
    function Say($what, [scriptblock] $select) {
        if ($Only -and $what -notin $Only.Split(',')) { return }
        "=== $what"
        try {
            $null = & $select; Start-Sleep -Milliseconds 400
            if (-not (Pane)) { $excel.CommandBars.ExecuteMso('ChartFormatSelection'); Start-Sleep -Milliseconds 1500 }
            $pane = Pane
            if (-not $pane) { '  no pane'; return }
            "  title '$($walker.GetFirstChild($pane).Current.Name)'"
            $tabs = @($pane.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $T::TabItem))))
            if ($tabs.Count -eq 0) { Expand-All $pane; Say-Tree $pane 1; return }
            foreach ($name in @($tabs | ForEach-Object { $_.Current.Name })) {
                $tab = $pane.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.AndCondition(
                    (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $T::TabItem)),
                    (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)))))
                if (-not $tab) { "  -- $name is gone"; continue }
                (Pattern $tab ([System.Windows.Automation.SelectionItemPattern])).Select(); Start-Sleep -Milliseconds 500
                $only = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $T::ListItem)
                $pages = @($pane.FindAll($Scope::Descendants, $only) | Where-Object { $_.Current.Name -match '^(Fill|Effects|Size|Text|Textbox|.* Options$)' } | ForEach-Object { $_.Current.Name })
                foreach ($page in $pages) {
                    "  -- '$name', page '$page'"
                    $item = @($pane.FindAll($Scope::Descendants, $only) | Where-Object { $_.Current.Name -eq $page })[0]
                    if (-not $item) { '     gone'; continue }
                    (Pattern $item ([System.Windows.Automation.SelectionItemPattern])).Select(); Start-Sleep -Milliseconds 500
                    Expand-All $pane
                    foreach ($group in $pane.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $T::Group)))) {
                        if ($walker.GetParent($group).Current.ControlType -eq $T::Group) { continue }
                        if (-not $group.Current.Name) { continue }
                        "    section '$($group.Current.Name)'"
                        Say-Tree $group 3
                    }
                }
            }
        } catch { "  ! $($_.Exception.Message)" }
    }
    $null = $sheet.Range('A1:C4').Select()
    $shape = $sheet.Shapes.AddChart2(-1, 51)
    $c = $shape.Chart
    $c.HasLegend = $true
    $c.Axes(1).HasTitle = $true; $c.Axes(2).HasTitle = $true
    $c.SeriesCollection(1).HasDataLabels = $true
    $null = $c.SeriesCollection(1).Trendlines().Add()
    $null = $shape.OLEFormat.Object.Activate()
    Say 'Legend' { $c.Legend.Select() }
    Say 'Title' { $c.ChartTitle.Select() }
    Say 'AxisTitle' { $c.Axes(2).AxisTitle.Select() }
    Say 'Series' { $c.SeriesCollection(1).Select() }
    Say 'Labels' { $c.SeriesCollection(1).DataLabels().Select() }
    Say 'ValueAxis' { $c.Axes(2).Select() }
    Say 'CategoryAxis' { $c.Axes(1).Select() }
    Say 'ChartArea' { $c.ChartArea.Select() }
    Say 'PlotArea' { $c.PlotArea.Select() }
    Say 'Point' { $c.SeriesCollection(1).Points(2).Select() }
    Say 'Label' { $c.SeriesCollection(1).Points(2).DataLabel.Select() }
    Say 'Gridlines' { $c.Axes(2).MajorGridlines.Select() }
    Say 'LegendEntry' { $c.Legend.LegendEntries(1).Select() }
    Say 'Trendline' { $c.SeriesCollection(1).Trendlines(1).Select() }
    $null = $c.SeriesCollection(1).ErrorBar(1, 1, 1, 5)
    Say 'ErrorBars' { $c.SeriesCollection(1).ErrorBars.Select() }
    $c.HasDataTable = $true
    Say 'DataTable' { $c.DataTable.Select() }
    $c.SeriesCollection(1).Trendlines(1).DisplayEquation = $true
    Say 'TrendlineLabel' { $c.SeriesCollection(1).Trendlines(1).DataLabel.Select() }
    $c.ChartType = 4
    $c.ChartGroups(1).HasDropLines = $true; $c.ChartGroups(1).HasHiLoLines = $true; $c.ChartGroups(1).HasUpDownBars = $true
    Say 'DropLines' { $c.ChartGroups(1).DropLines.Select() }
    Say 'HighLowLines' { $c.ChartGroups(1).HiLoLines.Select() }
    Say 'UpBars' { $c.ChartGroups(1).UpBars.Select() }
    Say 'DownBars' { $c.ChartGroups(1).DownBars.Select() }
    Say 'Line' { $c.SeriesCollection(1).Select() }
    $c.ChartType = 52; $c.ChartGroups(1).HasSeriesLines = $true
    Say 'SeriesLines' { $c.ChartGroups(1).SeriesLines.Select() }
    $c.ChartType = -4120
    Say 'Doughnut' { $c.SeriesCollection(1).Select() }
    Say 'Slice' { $c.SeriesCollection(1).Points(2).Select() }
    $null = $sheet.Range('A1').Select()
    $excel.Visible = $false
    $excel.Left, $excel.Top, $excel.Width, $excel.Height = $place
    $book.Close($false)
} finally {
    try { $excel.Visible = $false } catch {}
    Stop-OwnExcel $excel
}
