# Has Excel for Windows make shapes.xlsx: every AutoShape it can add, then
# shapes with the fills, lines, arrowheads, text, connectors and groups
# zcel draws.
#
#   pwsh tools/oracle/windows/make-shapes.ps1 [-Out dir] [-Pdf dir]
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle. With
# -Pdf each sheet is also exported there as a PDF, one page a sheet at
# 60%, from which measure-shapes.py takes the outlines Excel drew
# (the pictures themselves stay out of the repository).
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Pdf
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 600
try {
    # Page setup asks the printer; a network printer may not answer.
    foreach ($port in 0..15) {
        try { $x.ActivePrinter = 'Microsoft Print to PDF on Ne{0:00}:' -f $port; break } catch {}
    }
    $wb = $x.Workbooks.Add()
    # Columns are as wide as the font's digits: one every machine has.
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    function Page($name) {
        $s = if ($name -eq 'Presets 1') { $wb.Sheets(1) } else { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $s.Name = $name
        $p = $s.PageSetup
        $p.PaperSize = 1; $p.Zoom = 60                        # Letter: Excel shrinks A4 to it
        $p.LeftMargin = 0; $p.RightMargin = 0; $p.TopMargin = 0; $p.BottomMargin = 0
        $p.HeaderMargin = 0; $p.FooterMargin = 0
        $s
    }

    # ---- Every AutoShape, 100 by 60 points, six to a row ------------------
    $n = 0; $s = $null
    foreach ($type in 1..183) {
        if ($type -eq 138) { continue }                      # not a primitive
        $at = $n % 72
        if ($at -eq 0) { $s = Page "Presets $([int][math]::Floor($n / 72) + 1)" }
        $left = 20 + 130 * ($at % 6); $top = 20 + 90 * [math]::Floor($at / 6)
        try { $shape = $s.Shapes.AddShape($type, $left, $top, 100, 60) } catch { "no shape $type"; continue }
        $shape.Name = "T$type"
        $n++
    }

    # ---- Looks -------------------------------------------------------------
    $s = Page 'Looks'
    $script:at = 0
    function Put($name, $type = 1) {
        $left = 20 + 130 * ($script:at % 6); $top = 20 + 90 * [math]::Floor($script:at / 6)
        $script:at++
        $shape = $s.Shapes.AddShape($type, $left, $top, 100, 60)
        $shape.Name = $name
        $shape
    }
    # The gallery's styles: one preset of each row, and one of the later ones.
    foreach ($i in 1, 2, 9, 16, 23, 30, 37, 42, 44, 51, 58, 65, 72, 77) { $q = Put "style $i"; $q.ShapeStyle = $i }
    # Theme colours, lighter and darker.
    foreach ($b in 0.8, 0.6, 0.4, -0.25, -0.5) {
        $q = Put "accent2 $b"
        $q.Fill.ForeColor.ObjectThemeColor = 6
        $q.Fill.ForeColor.Brightness = $b
    }
    $q = Put 'half clear'; $q.Fill.ForeColor.RGB = 0x0000FF; $q.Fill.Transparency = 0.5
    $q = Put 'no fill'; $q.Fill.Visible = 0; $q.Line.Weight = [single] 3
    $q = Put 'no line'; $q.Line.Visible = 0
    # Gradients.
    foreach ($a in 0, 45, 90, 200) {
        $q = Put "linear $a"
        $q.Fill.TwoColorGradient(1, 1); $q.Fill.ForeColor.RGB = 0x0000FF; $q.Fill.BackColor.RGB = 0xFF0000
        $q.Fill.GradientAngle = $a
    }
    $q = Put 'from corner'; $q.Fill.TwoColorGradient(5, 1); $q.Fill.ForeColor.RGB = 0x00FFFF; $q.Fill.BackColor.RGB = 0x800000
    $q = Put 'from center'; $q.Fill.TwoColorGradient(7, 1); $q.Fill.ForeColor.RGB = 0x00FFFF; $q.Fill.BackColor.RGB = 0x800000
    $q = Put 'rainbow'; $q.Fill.PresetGradient(1, 1, 9)
    # Patterns.
    foreach ($p in 5, 14, 22, 26, 36) { $q = Put "pattern $p"; $q.Fill.Patterned($p); $q.Fill.ForeColor.RGB = 0x800000; $q.Fill.BackColor.RGB = 0xFFFFFF }
    # Dashes.
    foreach ($d in 2..12) { $q = Put "dash $d"; $q.Fill.Visible = 0; $q.Line.DashStyle = $d; $q.Line.Weight = [single] 2.25 }
    # Turned and flipped.
    foreach ($r in 30, 45, 90, 135, 200, 270, 315) { $q = Put "turned $r" 33; $q.Rotation = $r; $q.TextFrame2.TextRange.Text = "Turned $r" }
    $q = Put 'flipped' 33; $q.Flip(0)
    $q = Put 'upside down' 33; $q.Flip(1); $q.TextFrame2.TextRange.Text = 'Flip'

    # ---- Lines and connectors ------------------------------------------------
    $s = Page 'Lines'
    $script:at = 0
    function Line($name, $kind = 1) {
        $left = 20 + 130 * ($script:at % 6); $top = 20 + 90 * [math]::Floor($script:at / 6)
        $script:at++
        $shape = $s.Shapes.AddConnector($kind, $left, $top, $left + 100, $top + 60)
        $shape.Name = $name
        $shape
    }
    foreach ($h in 2..6) {
        foreach ($size in 1..3) {
            $q = Line "head $h size $size"
            $q.Line.Weight = [single] 1.5
            $q.Line.EndArrowheadStyle = $h; $q.Line.EndArrowheadLength = $size; $q.Line.EndArrowheadWidth = $size
            $q.Line.BeginArrowheadStyle = $h; $q.Line.BeginArrowheadLength = 4 - $size; $q.Line.BeginArrowheadWidth = $size
        }
    }
    foreach ($w in 0.25, 1.0, 4.5, 6.0) { $q = Line "weight $w"; $q.Line.Weight = [single] [single] $w; $q.Line.EndArrowheadStyle = 2 }
    $q = Line 'elbow' 2; $q.Line.EndArrowheadStyle = 2
    $q = Line 'curve' 3; $q.Line.EndArrowheadStyle = 2; $q.Line.Weight = [single] 2
    $q = Line 'curve open' 3; $q.Line.EndArrowheadStyle = 3; $q.Line.Weight = [single] 2
    $q = $s.Shapes.AddConnector(1, 120, 480, 20, 540); $q.Name = 'flipped line'; $q.Line.EndArrowheadStyle = 2
    foreach ($style in 2, 3, 4, 5) { $q = Line "compound $style"; $q.Line.Weight = [single] 6; $q.Line.Style = $style }
    # Two boxes joined at their sides.
    $a = $s.Shapes.AddShape(1, 20, 660, 80, 40); $a.Name = 'joined a'
    $b = $s.Shapes.AddShape(9, 220, 720, 80, 40); $b.Name = 'joined b'
    $q = $s.Shapes.AddConnector(2, 0, 0, 10, 10); $q.Name = 'join'
    $q.ConnectorFormat.BeginConnect($a, 4); $q.ConnectorFormat.EndConnect($b, 1)
    # Freeform.
    $f = $s.Shapes.BuildFreeform(0, 350, 660)
    $f.AddNodes(0, 0, 450, 660); $f.AddNodes(1, 0, 480, 680, 480, 710, 450, 720); $f.AddNodes(0, 0, 380, 740); $f.AddNodes(0, 0, 350, 660)
    $q = $f.ConvertToShape(); $q.Name = 'freeform'

    # ---- Text ------------------------------------------------------------------
    $s = Page 'Text'
    $script:at = 0
    function Text($name, $text) {
        $left = 20 + 190 * ($script:at % 4); $top = 20 + 110 * [math]::Floor($script:at / 4)
        $script:at++
        $shape = $s.Shapes.AddTextbox(1, $left, $top, 160, 80)
        $shape.Name = $name
        $shape.TextFrame2.AutoSize = 0
        $shape.Height = 80
        $shape.TextFrame2.TextRange.Text = $text
        # A font Windows has, where the theme's is one Office downloads.
        $shape.TextFrame2.TextRange.Font.Name = 'Calibri'
        $shape
    }
    $long = 'The quick brown fox jumps over the lazy dog and runs far away from here.'
    foreach ($h in 1..3) { $q = Text "across $h" $long; $q.TextFrame2.TextRange.ParagraphFormat.Alignment = $h }
    $q = Text 'justified' $long; $q.TextFrame2.TextRange.ParagraphFormat.Alignment = 4
    foreach ($v in 1, 3, 4) { $q = Text "down $v" 'Short'; $q.TextFrame2.VerticalAnchor = $v }
    $q = Text 'insets' $long; $q.TextFrame2.MarginLeft = 20; $q.TextFrame2.MarginTop = 15; $q.TextFrame2.MarginRight = 5
    $q = Text 'runs' 'Big red bold and small'
    $r = $q.TextFrame2.TextRange
    $r.Characters(1, 3).Font.Size = 24
    $r.Characters(5, 3).Font.Fill.ForeColor.RGB = 0x0000FF
    $r.Characters(9, 4).Font.Bold = -1; $r.Characters(9, 4).Font.Italic = -1; $r.Characters(14, 3).Font.UnderlineStyle = 2
    $r.Characters(18, 5).Font.Size = 8; $r.Characters(18, 5).Font.Name = 'Times New Roman'
    $q = Text 'paragraphs' "One`rTwo`rThree"
    $q.TextFrame2.TextRange.Paragraphs(2).ParagraphFormat.SpaceBefore = 6
    $q.TextFrame2.TextRange.Paragraphs(3).ParagraphFormat.SpaceWithin = 1.5
    $q = Text 'bullets' "One`rTwo which is long enough to go on to another line`rThree"
    $b = $q.TextFrame2.TextRange.ParagraphFormat; $b.Bullet.Visible = -1; $b.Bullet.Character = 8226; $b.LeftIndent = 14; $b.FirstLineIndent = -14
    $q = Text 'numbers' "One`rTwo`rThree"
    $b = $q.TextFrame2.TextRange.ParagraphFormat; $b.Bullet.Visible = -1; $b.Bullet.Type = 2; $b.Bullet.Style = 3; $b.LeftIndent = 18; $b.FirstLineIndent = -18
    $q = Text 'no wrap' $long; $q.TextFrame2.WordWrap = 0
    $q = Text 'shrunk' "$long $long $long"; $q.TextFrame2.AutoSize = 2
    $q = Text 'fitted' $long; $q.TextFrame2.AutoSize = 1
    foreach ($o in 2, 3) { $q = Text "way $o" 'Down the side of it'; $q.TextFrame2.Orientation = $o }
    $q = Text 'columns' "$long $long"; $q.TextFrame2.Column.Number = 2; $q.TextFrame2.Column.Spacing = 10
    $q = Text 'raised' 'x2 and H2O'; $q.TextFrame2.TextRange.Characters(2, 1).Font.Superscript = -1; $q.TextFrame2.TextRange.Characters(9, 1).Font.Subscript = -1
    $q = Text 'linked' 'x'; $s.Range('Z1').Value2 = 'From a cell'; $q.DrawingObject.Formula = '=Text!$Z$1'
    foreach ($w in 1.5, 0.8) { $q = Text "spaced $w" "$long"; $q.TextFrame2.TextRange.ParagraphFormat.SpaceWithin = [single] $w }
    $q = Text 'spaced exactly' $long; $q.TextFrame2.TextRange.ParagraphFormat.LineRuleWithin = 0; $q.TextFrame2.TextRange.ParagraphFormat.SpaceWithin = [single] 20.0
    $q = Text 'centred both ways' 'Mid'; $q.TextFrame2.VerticalAnchor = 3; $q.TextFrame2.HorizontalAnchor = 2
    # In shapes: the text's rectangle is the geometry's.
    $i = 0
    foreach ($type in 9, 7, 4, 33, 16, 21, 92, 106) {
        $q = $s.Shapes.AddShape($type, 20 + 190 * ($i % 4), 680 + 110 * [math]::Floor($i / 4), 160, 80)
        $q.Name = "in $type"; $q.TextFrame2.TextRange.Text = 'Text in a shape of some kind'; $q.TextFrame2.TextRange.Font.Name = 'Calibri'; $q.TextFrame2.VerticalAnchor = 3
        $i++
    }

    # ---- Groups -----------------------------------------------------------------
    $s = Page 'Groups'
    function Pair($p, $left, $top) {
        $a = $s.Shapes.AddShape(1, $left, $top, 60, 40); $a.Name = "$p box"; $a.TextFrame2.TextRange.Text = 'Box'
        $b = $s.Shapes.AddShape(33, $left + 80, $top + 30, 60, 40); $b.Name = "$p arrow"; $b.Rotation = 30
        $g = $s.Shapes.Range(@("$p box", "$p arrow")).Group(); $g.Name = $p
        $g
    }
    [void] (Pair 'plain' 20 20)
    $g = Pair 'stretched' 220 20; $g.LockAspectRatio = 0; $g.Width = $g.Width * 1.5; $g.Height = $g.Height * 0.8
    $g = Pair 'turned group' 20 150; $g.Rotation = 60
    $g = Pair 'flipped group' 220 150; $g.Flip(0)
    $a = Pair 'inner' 420 150
    $c = $s.Shapes.AddShape(9, 420, 250, 50, 50); $c.Name = 'outer oval'
    $g = $s.Shapes.Range(@('inner', 'outer oval')).Group(); $g.Name = 'nested'; $g.Rotation = 20

    $wb.Sheets(1).Activate()
    $wb.SaveAs("$Out\shapes.xlsx", 51)
    if ($Pdf) {
        $Pdf = [IO.Path]::GetFullPath($Pdf)
        New-Item -ItemType Directory -Force $Pdf | Out-Null
        foreach ($s in $wb.Sheets) { $s.ExportAsFixedFormat(0, "$Pdf\$($s.Name).pdf") }
    }
    "shapes.xlsx: $($wb.Sheets.Count) sheets, $n AutoShapes"
} finally { Stop-OwnExcel $x }
