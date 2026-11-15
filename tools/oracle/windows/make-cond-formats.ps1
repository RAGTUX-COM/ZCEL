# Has Excel for Windows make the conditional formatting fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out), each rule set
# through the object model as Excel's Edit Formatting Rule dialog sets it:
#
#   pwsh tools/oracle/windows/make-cond-formats.ps1 [-Out dir] [-Images dir]
#
# cf-options.xlsx: one column per rule, each with options of the dialog
#   set (data bars: ends of every type, fill, border, negative colours,
#   axis, direction, lengths, bar only; 2- and 3-colour scales with every
#   point type; icon sets reversed, icons only, `>` thresholds of every
#   type and custom icons).
# cf-bars.xlsx: data bars over negative and positive numbers with every
#   axis setting, lengths and direction, solid, with the values hidden. With
#   -Images, each column is pictured (Range.CopyPicture into a chart,
#   Chart.Export) as bar-<column>.png there, for measuring where Excel
#   draws each bar and axis.
# No person or path is stamped in these files, so they need no scrubbing.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false

# XlConditionValueTypes, XlDataBarAxisPosition, XlReadingOrder.
$Number = 0; $Lowest = 1; $Highest = 2; $Percent = 3; $Formula = 4; $Percentile = 5
$AutoMin = 6; $AutoMax = 7
$AxisAuto = 0; $AxisMiddle = 1; $AxisNone = 2
$Context = -5002; $LTR = -5003; $RTL = -5004

function Fill($s, $col, $values) {
    for ($r = 0; $r -lt $values.Count; $r++) { $s.Range("$col$($r + 1)").Value2 = $values[$r] }
    $s.Columns($col).ColumnWidth = 30
}
function Ends($b, $min, $max) {
    if ($min.Count -gt 1) { $b.MinPoint.Modify($min[0], $min[1]) } else { $b.MinPoint.Modify($min[0]) }
    if ($max.Count -gt 1) { $b.MaxPoint.Modify($max[0], $max[1]) } else { $b.MaxPoint.Modify($max[0]) }
}
# COM colours are 0xBBGGRR.
function Bgr([int] $rgb) { (($rgb -band 0xFF) -shl 16) -bor ($rgb -band 0xFF00) -bor (($rgb -shr 16) -band 0xFF) }

try {
    $mixed = @(-40, -20, -10, 0, 10, 30, 60)

    # ---- cf-options.xlsx ----------------------------------------------
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $s.Name = 'Options'
    foreach ($col in 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M') { Fill $s $col $mixed }
    $s.Range('N1').Value2 = -35; $s.Range('N2').Value2 = 5; $s.Range('N3').Value2 = -15

    # A: Excel's Data Bars menu bar, as its Gradient Fill Blue sets it.
    $b = $s.Range('A1:A7').FormatConditions.AddDatabar()
    Ends $b @($AutoMin) @($AutoMax)
    $b.BarColor.Color = Bgr 0x638EC6
    $b.BarFillType = 1
    $b.BarBorder.Type = 1; $b.BarBorder.Color.Color = Bgr 0x638EC6
    $b.AxisPosition = $AxisAuto; $b.AxisColor.Color = 0
    $b.NegativeBarFormat.ColorType = 0; $b.NegativeBarFormat.Color.Color = Bgr 0xFF0000
    $b.NegativeBarFormat.BorderColorType = 0; $b.NegativeBarFormat.BorderColor.Color = Bgr 0xFF0000
    # B: solid, a border of another colour, lowest and highest, bar only.
    $b = $s.Range('B1:B7').FormatConditions.AddDatabar()
    Ends $b @($Lowest) @($Highest)
    $b.BarColor.Color = Bgr 0x63C384
    $b.BarFillType = 0; $b.BarBorder.Type = 1; $b.BarBorder.Color.Color = Bgr 0xFF0000
    $b.ShowValue = $false
    # C: a number and a percent, the axis in the middle, green.
    $b = $s.Range('C1:C7').FormatConditions.AddDatabar()
    Ends $b @($Number, '-30') @($Percent, '80')
    $b.AxisPosition = $AxisMiddle; $b.AxisColor.Color = Bgr 0x00B050
    $b.NegativeBarFormat.ColorType = 0; $b.NegativeBarFormat.Color.Color = Bgr 0x7030A0
    # D: a formula and a percentile, no axis, negative bars like positive.
    $b = $s.Range('D1:D7').FormatConditions.AddDatabar()
    Ends $b @($Formula, '=$N$1') @($Percentile, '90')
    $b.AxisPosition = $AxisNone; $b.NegativeBarFormat.ColorType = 1
    # E: right to left, a negative border of its own.
    $b = $s.Range('E1:E7').FormatConditions.AddDatabar()
    Ends $b @($AutoMin) @($AutoMax)
    $b.Direction = $RTL; $b.AxisPosition = $AxisAuto
    $b.BarBorder.Type = 1; $b.BarBorder.Color.Color = 0
    $b.NegativeBarFormat.ColorType = 0; $b.NegativeBarFormat.Color.Color = Bgr 0xFF0000
    $b.NegativeBarFormat.BorderColorType = 0; $b.NegativeBarFormat.BorderColor.Color = Bgr 0xFFFF00
    # F: left to right, lengths 5 and 80.
    $b = $s.Range('F1:F7').FormatConditions.AddDatabar()
    Ends $b @($AutoMin) @($AutoMax)
    $b.Direction = $LTR; $b.AxisPosition = $AxisAuto
    $b.PercentMin = 5; $b.PercentMax = 80
    # G: a 2-colour scale, a number to a percent.
    $c = $s.Range('G1:G7').FormatConditions.AddColorScale(2)
    $c.ColorScaleCriteria(1).Type = $Number; $c.ColorScaleCriteria(1).Value = -10
    $c.ColorScaleCriteria(1).FormatColor.Color = Bgr 0xFCFCFF
    $c.ColorScaleCriteria(2).Type = $Percent; $c.ColorScaleCriteria(2).Value = 90
    $c.ColorScaleCriteria(2).FormatColor.Color = Bgr 0x63BE7B
    # H: a 3-colour scale, lowest, a formula and a percentile.
    $c = $s.Range('H1:H7').FormatConditions.AddColorScale(3)
    $c.ColorScaleCriteria(2).Type = $Formula; $c.ColorScaleCriteria(2).Value = '=$N$2'
    $c.ColorScaleCriteria(2).FormatColor.Color = Bgr 0x123456
    $c.ColorScaleCriteria(3).Type = $Percentile; $c.ColorScaleCriteria(3).Value = 95
    # I: 3 arrows reversed, icons only, `>` 0 as a number, a percentile.
    $i = $s.Range('I1:I7').FormatConditions.AddIconSetCondition()
    $i.IconSet = $wb.IconSets(1)
    $i.ReverseOrder = $true; $i.ShowIconOnly = $true
    $i.IconCriteria(2).Type = $Number; $i.IconCriteria(2).Value = 0; $i.IconCriteria(2).Operator = 5
    $i.IconCriteria(3).Type = $Percentile; $i.IconCriteria(3).Value = 80
    # J: custom icons: none, a red-to-black circle, a grey arrow.
    $i = $s.Range('J1:J7').FormatConditions.AddIconSetCondition()
    $i.IconSet = $wb.IconSets(4)
    $i.IconCriteria(1).Icon = -1
    $i.IconCriteria(2).Icon = 30
    $i.IconCriteria(3).Icon = 5
    # K: 5 quarters, a formula threshold and a `>` percent.
    $i = $s.Range('K1:K7').FormatConditions.AddIconSetCondition()
    $i.IconSet = $wb.IconSets(17)
    $i.IconCriteria(2).Type = $Formula; $i.IconCriteria(2).Value = '=$N$3'
    $i.IconCriteria(4).Operator = 5
    # L: 3 stars, an Excel 2010 style.
    $i = $s.Range('L1:L7').FormatConditions.AddIconSetCondition()
    $i.IconSet = $wb.IconSets(18)
    # M: 4 ratings with number thresholds.
    $i = $s.Range('M1:M7').FormatConditions.AddIconSetCondition()
    $i.IconSet = $wb.IconSets(12)
    foreach ($k in 2, 3, 4) { $i.IconCriteria($k).Type = $Number; $i.IconCriteria($k).Value = (($k - 2) * 25) }
    $wb.SaveAs("$Out\cf-options.xlsx", 51)
    $wb.Close($false)

    # ---- cf-bars.xlsx -------------------------------------------------
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $s.Name = 'Bars'
    $x.ActiveWindow.DisplayGridlines = $false
    $pos = @(0, 10, 20, 35, 50, 60, 70)
    $pos1 = @(10, 20, 30, 40, 50, 60, 70)
    $neg = @(-70, -60, -50, -35, -20, -10, 0)
    # column: values, min, max, axis, lengths, direction
    $cases = [ordered]@{
        A = @($mixed, @($AutoMin), @($AutoMax), $AxisAuto, @(10, 90), $Context)
        B = @($neg, @($AutoMin), @($AutoMax), $AxisAuto, @(10, 90), $Context)
        C = @($pos, @($Lowest), @($Highest), $AxisAuto, @(10, 90), $Context)
        D = @($pos1, @($Lowest), @($Highest), $AxisAuto, @(10, 90), $Context)
        E = @($mixed, @($AutoMin), @($AutoMax), $AxisNone, @(10, 90), $Context)
        F = @($mixed, @($AutoMin), @($AutoMax), $AxisMiddle, @(10, 90), $Context)
        G = @($mixed, @($AutoMin), @($AutoMax), $AxisAuto, @(10, 90), $RTL)
        H = @($mixed, @($Number, '-50'), @($Number, '100'), $AxisAuto, @(10, 90), $Context)
        I = @($mixed, @($Number, '-30'), @($Number, '80'), $AxisAuto, @(0, 100), $Context)
        J = @($pos, @($Number, '20'), @($Number, '50'), $AxisAuto, @(0, 100), $Context)
        K = @($pos, @($AutoMin), @($AutoMax), $AxisNone, @(10, 90), $Context)
        L = @($mixed, @($AutoMin), @($AutoMax), $AxisAuto, @(0, 100), $Context)
    }
    foreach ($col in $cases.Keys) {
        $o = $cases[$col]
        Fill $s $col $o[0]
        $b = $s.Range("$($col)1:$($col)7").FormatConditions.AddDatabar()
        Ends $b $o[1] $o[2]
        $b.AxisPosition = $o[3]
        $b.NegativeBarFormat.ColorType = 0; $b.NegativeBarFormat.Color.Color = Bgr 0xFF0000
        $b.ShowValue = $false; $b.BarFillType = 0; $b.Direction = $o[5]
        $b.PercentMin = $o[4][0]; $b.PercentMax = $o[4][1]
    }
    $s.Rows('1:7').RowHeight = 24
    if ($Images) {
        $Images = [IO.Path]::GetFullPath($Images)
        New-Item -ItemType Directory -Force $Images | Out-Null
        foreach ($col in $cases.Keys) {
            $r = $s.Range("$($col)1:$($col)7")
            $r.CopyPicture(1, 2)
            $co = $s.ChartObjects().Add(0, 300, $r.Width + 4, $r.Height + 4)
            $co.Chart.ChartArea.Format.Line.Visible = 0
            $co.Activate(); $co.Chart.Paste()
            $co.Chart.Export("$Images\bar-$col.png") | Out-Null
            $co.Delete()
        }
    }
    $wb.SaveAs("$Out\cf-bars.xlsx", 51)
    $wb.Close($false)
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
}
