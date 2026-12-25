# Has a hidden Excel for Windows make format-pane.xlsx: a shape for each
# setting of the Format Shape pane, set through the object model and named
# after it, for crates/zcel_io/tests/format_pane.rs to read.
#
#   pwsh tools/oracle/windows/make-format-pane.ps1 [-Out dir]
#   python tools/oracle/windows/scrub.py <dir>/format-pane.xlsx
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 400
try {
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    $s = $wb.Worksheets.Item(1)
    $script:n = 0
    function Make($name, [scriptblock] $set) {
        $b = $s.Shapes.AddShape(1, 20 + 140 * ($script:n % 6), 20 + 90 * [math]::Floor($script:n / 6), 100, 60)
        $script:n++
        $b.TextFrame2.TextRange.Text = 'abc'
        $b.Name = $name
        if ($set) { & $set $b }
    }
    Make 'plain'
    Make 'move' { $args[0].Placement = 2 }
    Make 'free' { $args[0].Placement = 3 }
    Make 'not printed' { $args[0].DrawingObject.PrintObject = $false }
    Make 'unlocked' { $args[0].Locked = $false }
    Make 'text unlocked' { $args[0].DrawingObject.LockedText = $false }
    Make 'ratio' { $args[0].LockAspectRatio = -1 }
    Make 'middle' { $args[0].TextFrame2.VerticalAnchor = 3 }
    Make 'top centered' { $args[0].TextFrame2.VerticalAnchor = 1; $args[0].TextFrame2.HorizontalAnchor = 2 }
    Make 'down' { $args[0].TextFrame2.Orientation = 3 }
    Make 'up' { $args[0].TextFrame2.Orientation = 2 }
    Make 'grow' { $args[0].TextFrame2.AutoSize = 1 }
    Make 'shrink' { $args[0].TextFrame2.AutoSize = 2 }
    Make 'overflow' { $args[0].TextFrame.HorizontalOverflow = 0; $args[0].TextFrame.VerticalOverflow = 0 }
    Make 'margins' {
        $t = $args[0].TextFrame2
        $t.MarginLeft = 14.4; $t.MarginTop = 0; $t.MarginRight = 7.2; $t.MarginBottom = 3.6
    }
    Make 'no wrap' { $args[0].TextFrame2.WordWrap = 0 }
    Make 'clear' { $args[0].Fill.Transparency = 0.4 }
    Make 'no fill' { $args[0].Fill.Visible = 0 }
    Make 'pattern' {
        $f = $args[0].Fill
        $f.Patterned(22); $f.ForeColor.RGB = 255; $f.BackColor.RGB = 65535
    }
    Make 'gradient' {
        $f = $args[0].Fill
        $f.TwoColorGradient(1, 1); $f.GradientAngle = 45
        $f.GradientStops.Insert(255, 0.25, 0.5)
    }
    Make 'from center' { $args[0].Fill.TwoColorGradient(7, 1) }
    Make 'line' {
        $l = $args[0].Line
        $l.Weight = 6; $l.Style = 5; $l.DashStyle = 4; $l.Transparency = 0.25
    }
    Make 'no line' { $args[0].Line.Visible = 0 }
    Make 'shadow' {
        $e = $args[0].Shadow
        $e.Visible = -1; $e.Blur = 10; $e.OffsetX = 3; $e.OffsetY = 4; $e.Transparency = 0.3; $e.Size = 110
        $e.ForeColor.RGB = 255
    }
    Make 'glow' { $e = $args[0].Glow; $e.Radius = 12; $e.Color.RGB = 255; $e.Transparency = 0.5 }
    Make 'soft' { $args[0].SoftEdge.Radius = 7 }
    Make 'reflection' {
        $e = $args[0].Reflection
        $e.Type = 1; $e.Size = 40; $e.Blur = 5; $e.Offset = 3; $e.Transparency = 0.6
    }
    Make 'text line' {
        $l = $args[0].TextFrame2.TextRange.Font.Line
        $l.Visible = -1; $l.ForeColor.RGB = 255; $l.Weight = 1.5
    }
    Make 'text no fill' { $args[0].TextFrame2.TextRange.Font.Fill.Visible = 0 }
    Make 'text gradient' { $args[0].TextFrame2.TextRange.Font.Fill.TwoColorGradient(1, 1) }
    $b = $s.Shapes.AddLine(20, 600, 120, 640)
    $b.Name = 'heads'
    $b.Line.BeginArrowheadStyle = 2
    $b.Line.EndArrowheadStyle = 5; $b.Line.EndArrowheadLength = 3; $b.Line.EndArrowheadWidth = 1
    $wb.SaveAs((Join-Path $Out 'format-pane.xlsx'), 51)
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
