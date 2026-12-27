# Reads from each file, in a hidden Excel, what the letters of its shapes
# look like: a line for every shape with its style, transform, paint, line
# and effects as Excel's object model tells them. Two files made of the
# same letters, one by Excel and one by zcel, read alike.
#
#   ZCEL_ORACLE_DIR=<dir> cargo test -p zcel_io --test wordart -- --ignored
#   pwsh tools/oracle/windows/open-check.ps1 <dir>/wordart-new.xlsx <dir>/wordart-worked.xlsx
#   pwsh tools/oracle/windows/read-wordart.ps1 <dir>/wordart-new.xlsx > ours.txt
#   pwsh tools/oracle/windows/read-wordart.ps1 crates/zcel_io/tests/fixtures/excel-oracle/wordart-applied.xlsx > theirs.txt
param([Parameter(Mandatory, ValueFromRemainingArguments)] [string[]] $Files)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
try {
    foreach ($file in $Files) {
        $wb = $x.Workbooks.Open((Resolve-Path -LiteralPath $file).ProviderPath, 0, $true)
        $said = foreach ($sheet in $wb.Worksheets) {
            foreach ($shape in $sheet.Shapes) {
                $t = $shape.TextFrame2
                if (-not $t.HasText) { continue }
                $f = $t.TextRange.Font
                $say = { param($v) if ($v -is [string]) { $v } else { [math]::Round([double] $v, 2) } }
                $of = [ordered] @{
                    text = $t.TextRange.Text; warp = $t.WarpFormat
                    size = $f.Size; bold = $f.Bold; caps = $f.Allcaps
                    fill = $f.Fill.Visible, $f.Fill.Type, $f.Fill.ForeColor.RGB, $f.Fill.BackColor.RGB, $f.Fill.Transparency, $f.Fill.Pattern
                    line = $f.Line.Visible, $f.Line.Weight, $f.Line.ForeColor.RGB
                    shadow = $f.Shadow.Visible, $f.Shadow.Style, $f.Shadow.Blur, $f.Shadow.OffsetX, $f.Shadow.OffsetY, $f.Shadow.Size, $f.Shadow.ForeColor.RGB, $f.Shadow.Transparency
                    glow = $f.Glow.Radius, $f.Glow.Color.RGB, $f.Glow.Transparency
                    reflection = $f.Reflection.Type, $f.Reflection.Size, $f.Reflection.Offset, $f.Reflection.Blur, $f.Reflection.Transparency
                    bevel = $t.ThreeD.BevelTopType, $t.ThreeD.BevelTopInset, $t.ThreeD.BevelTopDepth
                }
                $parts = foreach ($key in $of.Keys) { "$key " + (($of[$key] | ForEach-Object { & $say $_ }) -join ' ') }
                "$($shape.Name): " + ($parts -join '; ')
            }
        }
        $wb.Close($false)
        $said | Sort-Object
    }
} finally { Stop-OwnExcel $x }
