# Has Excel for Windows make secondary-axes.xlsx, columns with others on the
# secondary axes, one chart for each way those axes cross, run and are
# labelled:
#
#   pwsh tools/oracle/windows/make-secondary-axes.ps1 [-Out dir]
#   pwsh tools/oracle/windows/make-secondary-axes.ps1 -Read file
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle. With
# -Read it prints what Excel says of the axes of each chart in a file, and
# where the columns are, to compare one zcel saved (the test
# `write_secondary_axes_for_excel` of secondary_axes.rs) with Excel's.
#
# In a file `crosses` is said by the axis that is moved; in Excel's object
# model `Crosses` is said by the one it is moved along.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Read
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$category, $value = 1, 2
$auto, $max, $min = -4105, 2, 4
$low, $high, $none = -4134, -4127, -4142
$cases = [ordered]@{
    Plain         = { param($c) }
    Low           = { param($c) $c.Axes($value, 2).TickLabelPosition = $low }
    None          = { param($c) $c.Axes($value, 2).TickLabelPosition = $none }
    Shown         = { param($c) $c.HasAxis($category, 2) = $true }
    ShownAuto     = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($value, 2).Crosses = $auto }
    ShownAt       = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($value, 2).CrossesAt = 0.1 }
    ShownLow      = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($category, 2).TickLabelPosition = $low }
    ShownHigh     = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($value, 2).Crosses = $min; $c.Axes($category, 2).TickLabelPosition = $high }
    HiddenAgain   = { param($c) $c.HasAxis($category, 2) = $true; $c.HasAxis($category, 2) = $false }
    ValueAuto     = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($category, 2).Crosses = $auto }
    ValueAt       = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($category, 2).CrossesAt = 3 }
    NamesReversed = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($category, 2).ReversePlotOrder = $true }
    ValueReversed = { param($c) $c.HasAxis($category, 2) = $true; $c.Axes($value, 2).ReversePlotOrder = $true }
}
$x = Start-OwnExcel -Seconds 300
try {
    if ($Read) {
        $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($Read), 0, $true)
        foreach ($s in $wb.Sheets) {
            foreach ($o in $s.ChartObjects()) {
                $c = $o.Chart
                "$($s.Name) $($o.Name)"
                foreach ($group in 1, 2) {
                    foreach ($type in $category, $value) {
                        $said = "  axis $type $group shown=$($c.HasAxis($type, $group))"
                        try {
                            $a = $c.Axes($type, $group)
                            $said += " crosses=$($a.Crosses) labels=$($a.TickLabelPosition) reversed=$($a.ReversePlotOrder)"
                            $said += ' at={0:n2} left={1:n0} top={2:n0}' -f $a.CrossesAt, $a.Left, $a.Top
                        } catch { }
                        $said
                    }
                }
                foreach ($n in 1..4) {
                    $p = $c.FullSeriesCollection(2).Points($n)
                    '  column {0} {1:n0} {2:n0} {3:n0}' -f $n, $p.Left, $p.Top, $p.Height
                }
            }
        }
        $wb.Close($false)
        return
    }
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $rows = 'Month North South', 'Jan 10 0.3', 'Feb 40 -0.25', 'Mar 25 0.15', 'Apr 35 0.2'
    for ($r = 0; $r -lt 5; $r++) {
        $cells = $rows[$r].Split(' ')
        for ($k = 0; $k -lt 3; $k++) { $s.Cells($r + 1, $k + 1).Formula = $cells[$k] }
    }
    $n = 0
    foreach ($type in 51, 57) {
        foreach ($name in $cases.Keys) {
            if ($type -eq 57 -and $name -notin 'Low', 'Shown', 'ValueAuto') { continue }
            $o = $s.Shapes.AddChart2(201, $type, 200 + 380 * ($n % 4), 10 + 250 * [Math]::Floor($n / 4), 360, 230)
            $o.Name = $name + $(if ($type -eq 57) { 'Bars' })
            $c = $o.Chart
            $c.SetSourceData($s.Range('A1:C5'))
            $c.FullSeriesCollection(2).AxisGroup = 2
            & $cases[$name] $c
            $n++
        }
    }
    $wb.RemovePersonalInformation = $true
    $file = Join-Path ([IO.Path]::GetFullPath($Out)) 'secondary-axes.xlsx'
    $wb.SaveAs($file, 51)
    $wb.Close($false)
    "$n charts in $file"
} finally {
    Stop-OwnExcel $x
}
