# Opens a workbook in which zcel set shapes as the Format Shape pane does
# and says what a hidden Excel reads of each shape whose name begins with
# "made", a line a shape: only what the name says was set.
#
#   ZCEL_ORACLE_DIR=<dir> cargo test -p zcel_io --test format_pane -- --ignored write_files_for_excel
#   pwsh tools/oracle/windows/check-format-pane.ps1 <dir>\made-format-pane.xlsx
param([Parameter(Mandatory)][string] $File)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
try {
    # Opened as it is: a file Excel had to repair would not open here.
    $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($File), 0, $true)
    foreach ($p in $wb.Worksheets.Item(1).Shapes) {
        if (-not $p.Name.StartsWith('made ')) { continue }
        $t = $p.TextFrame2; $f = $p.Fill; $l = $p.Line; $g = $p.Shadow
        $said = switch -Regex ($p.Name.Substring(5)) {
            '^rules' { 'prints {0}, locked {1}, text locked {2}, ratio {3}, placement {4}' -f $p.DrawingObject.PrintObject, $p.Locked, $p.DrawingObject.LockedText, $p.LockAspectRatio, $p.Placement }
            '^body' {
                'anchor {0}/{1}, way {2}, autosize {3}, wrap {4}, margins {5} {6} {7} {8}, overflow {9}/{10}' -f $t.VerticalAnchor, $t.HorizontalAnchor,
                    $t.Orientation, $t.AutoSize, $t.WordWrap, $t.MarginLeft, $t.MarginTop, $t.MarginRight, $t.MarginBottom,
                    $p.TextFrame.HorizontalOverflow, $p.TextFrame.VerticalOverflow
            }
            '^fill' {
                $stops = if ($f.Type -eq 3) {
                    foreach ($i in 1..$f.GradientStops.Count) { $q = $f.GradientStops.Item($i); '{0:n2}:{1:x6}:{2:n2}' -f $q.Position, $q.Color.RGB, $q.Transparency }
                }
                $angle = try { '{0:n1}' -f $f.GradientAngle } catch { 'none' }
                'visible {0}, type {1}, pattern {2}, fore {3:x6}, back {4:x6}, clear {5:n2}, style {6}, angle {7}, stops {8}, turns {9}' -f $f.Visible, $f.Type, $f.Pattern,
                    $f.ForeColor.RGB, $f.BackColor.RGB, $f.Transparency, $f.GradientStyle, $angle, ($stops -join ' '), $f.RotateWithObject
            }
            '^line' {
                'visible {0}, weight {1}, style {2}, dash {3}, clear {4:n2}, begin {5}, end {6} {7} {8}' -f $l.Visible, $l.Weight, $l.Style, $l.DashStyle, $l.Transparency,
                    $l.BeginArrowheadStyle, $l.EndArrowheadStyle, $l.EndArrowheadWidth, $l.EndArrowheadLength
            }
            '^shadow' { 'visible {0}, blur {1:n1}, by {2:n1} {3:n1}, clear {4:n2}, size {5:n0}, color {6:x6}' -f $g.Visible, $g.Blur, $g.OffsetX, $g.OffsetY, $g.Transparency, $g.Size, $g.ForeColor.RGB }
            '^glow' { 'radius {0:n1}, clear {1:n2}, color {2:x6}' -f $p.Glow.Radius, $p.Glow.Transparency, $p.Glow.Color.RGB }
            '^soft' { 'radius {0:n1}' -f $p.SoftEdge.Radius }
            '^reflection' { 'size {0:n1}, blur {1:n1}, offset {2:n1}, clear {3:n2}' -f $p.Reflection.Size, $p.Reflection.Blur, $p.Reflection.Offset, $p.Reflection.Transparency }
            '^letters' {
                $r = $t.TextRange.Font
                'fill {0} type {1} {2:x6} clear {3:n2}, line {4} {5} {6:x6}' -f $r.Fill.Visible, $r.Fill.Type, $r.Fill.ForeColor.RGB, $r.Fill.Transparency, $r.Line.Visible, $r.Line.Weight, $r.Line.ForeColor.RGB
            }
        }
        '{0}: {1}' -f $p.Name, $said
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
