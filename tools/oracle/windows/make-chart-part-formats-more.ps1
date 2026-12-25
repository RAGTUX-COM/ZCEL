# Has Excel for Windows format more parts of charts through the object
# model, as make-chart-part-formats.ps1 does the first of them
# (crates/zcel_io/tests/chart_part_formats_more.rs): boxes of titles,
# legend entries, single labels, trendlines, error bars, data tables,
# italics, underlines, fonts and colours of the theme, and parts added to
# a chart whose area is dark.
#
#   pwsh tools/oracle/windows/make-chart-part-formats-more.ps1
#
# chart-part-formats-more.xlsx has a pair of sheets for each thing set,
# named after it: TitleBoxWas with the chart before, TitleBox with the
# same chart and that set.
#
#   pwsh tools/oracle/windows/make-chart-part-formats-more.ps1 -Check file.xlsx
#
# prints what Excel reads of the same properties of every chart of a
# workbook, which is how a file zcel wrote is read back.
#
# Excel stays hidden. Scrub with scrub.py before committing. PowerShell 7
# and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $line, $pie = 51, 4, 5
$red, $green, $blue = 0x0000FF, 0x50B000, 0xC07000   # as COM counts: blue, green, red
$rows = 'Month North South', 'Jan 10 30', 'Feb 40 25', 'Mar 25 15'

function Letters($font) {
    $font.Bold = -1
    $font.Size = 12
    $font.Fill.ForeColor.RGB = $red
}

# Sheet, XlChartType, what its chart has before, and what is set on it.
$titles = { param($c) foreach ($n in 1, 2) { $c.Axes($n).HasTitle = $true } }
$labels = { param($c) $c.SeriesCollection(1).HasDataLabels = $true }
$trend = { param($c) $null = $c.SeriesCollection(1).Trendlines().Add() }
$bars = { param($c) $null = $c.SeriesCollection(1).ErrorBar(1, 1, 1, 5) }
$table = { param($c) $c.HasDataTable = $true }
$dark = { param($c) $c.ChartArea.Format.Fill.ForeColor.RGB = 0 }
$none = { param($c) }
$cases = @(
    @('TitleBox', $column, $none, { param($c)
        $c.ChartTitle.Format.Fill.ForeColor.RGB = $green
        $c.ChartTitle.Format.Line.Visible = -1
        $c.ChartTitle.Format.Line.ForeColor.RGB = $blue
        $c.ChartTitle.Format.Line.Weight = 1.5 }),
    @('AxisTitleBox', $column, $titles, { param($c)
        $c.Axes(2).AxisTitle.Format.Fill.ForeColor.RGB = $green
        $c.Axes(2).AxisTitle.Format.Line.Visible = -1
        $c.Axes(2).AxisTitle.Format.Line.ForeColor.RGB = $blue }),
    @('SliceLine', $pie, $none, { param($c)
        $c.SeriesCollection(1).Points(2).Format.Line.ForeColor.RGB = $red
        $c.SeriesCollection(1).Points(2).Format.Line.Weight = 3 }),
    @('EntryText', $column, $none, { param($c)
        $f = $c.Legend.LegendEntries(1).Font
        $f.Bold = $true; $f.Size = 12; $f.Color = $red }),
    @('LabelText', $column, $labels, { param($c)
        Letters $c.SeriesCollection(1).Points(2).DataLabel.Format.TextFrame2.TextRange.Font }),
    @('LabelBox', $column, $labels, { param($c)
        $f = $c.SeriesCollection(1).Points(2).DataLabel.Format
        $f.Fill.ForeColor.RGB = $green
        $f.Line.Visible = -1
        $f.Line.ForeColor.RGB = $blue }),
    @('Trendline', $column, $trend, { param($c)
        $f = $c.SeriesCollection(1).Trendlines(1).Format.Line
        $f.ForeColor.RGB = $red; $f.Weight = 3; $f.DashStyle = 4 }),
    @('ErrorBars', $column, $bars, { param($c)
        $f = $c.SeriesCollection(1).ErrorBars.Format.Line
        $f.ForeColor.RGB = $red; $f.Weight = 2.25; $f.DashStyle = 4 }),
    @('TableLine', $column, $table, { param($c)
        $f = $c.DataTable.Format.Line
        $f.ForeColor.RGB = $red; $f.Weight = 1.5 }),
    @('TableText', $column, $table, { param($c)
        $f = $c.DataTable.Font
        $f.Bold = $true; $f.Size = 12; $f.Color = $red }),
    @('TableFill', $column, $table, { param($c) $c.DataTable.Format.Fill.ForeColor.RGB = $green }),
    @('LegendItalic', $column, $none, { param($c)
        $f = $c.Legend.Format.TextFrame2.TextRange.Font
        $f.Italic = -1; $f.UnderlineStyle = 2 }),
    @('LegendFont', $column, $none, { param($c)
        $c.Legend.Format.TextFrame2.TextRange.Font.Name = 'Courier New' }),
    @('TitleFont', $column, $none, { param($c)
        $f = $c.ChartTitle.Format.TextFrame2.TextRange.Font
        $f.Italic = -1; $f.UnderlineStyle = 2; $f.Name = 'Courier New' }),
    @('AxisFont', $column, $none, { param($c)
        $f = $c.Axes(1).TickLabels.Font
        $f.Italic = $true; $f.Underline = 2; $f.Name = 'Courier New' }),
    @('ThemeFill', $column, $none, { param($c) $c.PlotArea.Format.Fill.ForeColor.ObjectThemeColor = 5 }),
    @('ThemeTint', $column, $none, { param($c)
        $c.PlotArea.Format.Fill.ForeColor.ObjectThemeColor = 5
        $c.PlotArea.Format.Fill.ForeColor.Brightness = 0.6 }),
    @('ThemeLine', $column, $none, { param($c)
        $c.PlotArea.Format.Line.Visible = -1
        $c.PlotArea.Format.Line.ForeColor.ObjectThemeColor = 13
        $c.PlotArea.Format.Line.ForeColor.Brightness = 0.5 }),
    @('ThemeText', $column, $none, { param($c)
        $f = $c.Legend.Format.TextFrame2.TextRange.Font.Fill.ForeColor
        $f.ObjectThemeColor = 15; $f.Brightness = 0.4 }),
    @('ThemeSeries', $column, $none, { param($c)
        $c.SeriesCollection(1).Format.Fill.ForeColor.ObjectThemeColor = 10
        $c.SeriesCollection(1).Format.Fill.ForeColor.Brightness = -0.25 }),
    @('LineNoLine', $line, $none, { param($c) $c.SeriesCollection(1).Format.Line.Visible = 0 }),
    @('DarkTitles', $column, $dark, $titles),
    @('DarkLabels', $column, $dark, $labels),
    @('DarkTable', $column, $dark, $table),
    @('DarkBars', $column, $dark, $bars),
    @('DarkGrid', $column, $dark, { param($c)
        $c.Axes(1).HasMajorGridlines = $true; $c.Axes(2).HasMinorGridlines = $true }),
    @('DarkLegend', $column, { param($c)
        $c.HasLegend = $false; $c.HasTitle = $false; $c.ChartArea.Format.Fill.ForeColor.RGB = 0 }, { param($c)
        $c.HasLegend = $true; $c.HasTitle = $true })
)

function Hex($bgr) {
    $n = [int]$bgr
    '{0:X2}{1:X2}{2:X2}' -f ($n -band 255), (($n -shr 8) -band 255), (($n -shr 16) -band 255)
}
function Shape($what, $format) {
    $fill = if ($format.Fill.Visible) { Hex $format.Fill.ForeColor.RGB } else { 'none' }
    $ln = if ($format.Line.Visible) {
        "$(Hex $format.Line.ForeColor.RGB) $($format.Line.Weight)pt dash $($format.Line.DashStyle)"
    } else { 'none' }
    "  $what fill $fill line $ln"
}
function Text($what, $font) {
    "  $what text bold $([bool]$font.Bold) italic $([bool]$font.Italic) underline $($font.Underline) size $($font.Size) colour $(Hex $font.Color) font $($font.Name)"
}
function Read-Chart($sheet, $c) {
    "$($sheet.Name)"
    Shape 'Chart Area' $c.ChartArea.Format
    Shape 'Plot Area' $c.PlotArea.Format
    if ($c.HasTitle) {
        Shape 'Chart Title' $c.ChartTitle.Format
        Text 'Chart Title' $c.ChartTitle.Font
    }
    if ($c.HasLegend) {
        Shape 'Legend' $c.Legend.Format
        Text 'Legend' $c.Legend.Font
        for ($e = 1; $e -le $c.Legend.LegendEntries().Count; $e++) { Text "Legend Entry $e" $c.Legend.LegendEntries($e).Font }
    }
    if ($c.HasDataTable) {
        Shape 'Data Table' $c.DataTable.Format
        Text 'Data Table' $c.DataTable.Font
    }
    foreach ($n in 1, 2) {
        if ($c.HasAxis($n)) {
            $axis = $c.Axes($n)
            $what = if ($n -eq 1) { 'Category Axis' } else { 'Value Axis' }
            Shape $what $axis.Format
            Text $what $axis.TickLabels.Font
            if ($axis.HasTitle) {
                Shape "$what Title" $axis.AxisTitle.Format
                Text "$what Title" $axis.AxisTitle.Font
            }
            if ($axis.HasMajorGridlines) { Shape "$what Major Gridlines" $axis.MajorGridlines.Format }
        }
    }
    for ($i = 1; $i -le $c.SeriesCollection().Count; $i++) {
        $s = $c.SeriesCollection($i)
        Shape "Series $i" $s.Format
        for ($p = 1; $p -le $s.Points().Count; $p++) { Shape "Series $i Point $p" $s.Points($p).Format }
        if ($s.HasDataLabels) {
            Shape "Series $i Data Labels" $s.DataLabels().Format
            Text "Series $i Data Labels" $s.DataLabels().Font
            for ($p = 1; $p -le $s.Points().Count; $p++) {
                Shape "Series $i Label $p" $s.Points($p).DataLabel.Format
                Text "Series $i Label $p" $s.Points($p).DataLabel.Font
            }
        }
        if ($s.HasErrorBars) { Shape "Series $i Error Bars" $s.ErrorBars.Format }
        try {
            for ($t = 1; $t -le $s.Trendlines().Count; $t++) { Shape "Series $i Trendline $t" $s.Trendlines($t).Format }
        } catch {}
    }
}

$excel = Start-OwnExcel -Seconds 600
try {
    $excel.DisplayAlerts = $false
    if ($Check) {
        $book = $excel.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        foreach ($sheet in $book.Worksheets) {
            foreach ($o in $sheet.ChartObjects()) { Read-Chart $sheet $o.Chart }
        }
        $book.Close($false)
        return
    }
    $book = $excel.Workbooks.Add()
    while ($book.Sheets.Count -gt 1) { $book.Sheets($book.Sheets.Count).Delete() }
    $first = $true
    foreach ($case in $cases) {
        $name, $type, $before, $set = $case
        foreach ($done in $false, $true) {
            $sheet = if ($first) { $book.Sheets(1) } else {
                $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
            }
            $first = $false
            $sheet.Name = if ($done) { $name } else { "${name}Was" }
            for ($r = 0; $r -lt $rows.Count; $r++) {
                $cells = $rows[$r].Split(' ')
                for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
            }
            $null = $sheet.Range($(if ($type -eq $pie) { 'A1:B4' } else { 'A1:C4' })).Select()
            $chart = $sheet.Shapes.AddChart2(-1, $type).Chart
            $chart.HasLegend = $true
            & $before $chart
            if ($done) { & $set $chart }
            Read-Chart $sheet $chart
        }
    }
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-part-formats-more.xlsx", 51)
    'wrote chart-part-formats-more.xlsx'
} finally {
    Stop-OwnExcel $excel
}
