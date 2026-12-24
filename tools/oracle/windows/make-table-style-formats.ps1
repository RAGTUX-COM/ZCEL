# Makes the fixture of table and PivotTable styles whose elements have
# the formats zcel does not model whole (a pattern fill of two colours, a
# gradient, a struck-through font in a tinted theme colour, borders of
# several kinds with inner ones, wide stripes), to check that a save
# keeps them as the file had them:
#
#   pwsh tools/oracle/windows/make-table-style-formats.ps1 [-Out dir]
#
# In -Out (default crates/zcel_io/tests/fixtures/excel-oracle):
#   table-style-formats.xlsx   "Rich" for tables, "Rich Pivot" for
#                              PivotTables, a table in "Rich"
# Excel stamps the account's name in it: scrub it with scrub.py before
# committing. PowerShell 7 and Excel.
#
# With -Check file, nothing is made: the styles of that file are printed
# as Excel reads them, to compare a save of zcel's with the fixture.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

function Format-Rgb($v) {
    if ($null -eq $v -or $v -is [DBNull]) { return '-' }
    $n = [int] $v
    '{0:X2}{1:X2}{2:X2}' -f ($n -band 0xFF), (($n -shr 8) -band 0xFF), (($n -shr 16) -band 0xFF)
}
function Read-Or($block) { try { $v = & $block; if ($null -eq $v -or $v -is [DBNull]) { '-' } else { "$v" } } catch { '?' } }

function Show-Styles($book) {
    "default table style: $($book.DefaultTableStyle.Name)"
    "default pivot style: $($book.DefaultPivotTableStyle.Name)"
    foreach ($style in $book.TableStyles) {
        if ($style.BuiltIn) { continue }
        "style $($style.Name)`ttables=$($style.ShowAsAvailableTableStyle)`tpivots=$($style.ShowAsAvailablePivotTableStyle)"
        foreach ($i in 0..27) {
            $e = $style.TableStyleElements($i)
            if (-not $e.HasFormat) { continue }
            $in = $e.Interior
            $f = $e.Font
            $size = Read-Or { $e.StripeSize }
            "  element $i size=$size"
            "    font bold=$(Read-Or { $f.Bold }) italic=$(Read-Or { $f.Italic }) strike=$(Read-Or { $f.Strikethrough }) underline=$(Read-Or { $f.Underline }) color=$(Format-Rgb $f.Color) theme=$(Read-Or { $f.ThemeColor }) tint=$(Read-Or { [math]::Round($f.TintAndShade, 4) })"
            $pattern = Read-Or { $in.Pattern }
            "    fill pattern=$pattern color=$(Format-Rgb $in.Color) theme=$(Read-Or { $in.ThemeColor }) tint=$(Read-Or { [math]::Round($in.TintAndShade, 4) }) patterncolor=$(Format-Rgb $in.PatternColor) patterntheme=$(Read-Or { $in.PatternThemeColor }) patterntint=$(Read-Or { [math]::Round($in.PatternTintAndShade, 4) })"
            if ($pattern -eq '4000' -or $pattern -eq '4001') {
                $stops = Read-Or { @($in.Gradient.ColorStops | ForEach-Object { "$([math]::Round($_.Position, 3)):$(Format-Rgb $_.Color)/$(Read-Or { $_.ThemeColor })/$(Read-Or { [math]::Round($_.TintAndShade, 4) })" }) -join ' ' }
                "    gradient degree=$(Read-Or { $in.Gradient.Degree }) stops=$stops"
            }
            $lines = foreach ($b in 7, 8, 9, 10, 11, 12) {
                try {
                    $edge = $e.Borders($b)
                    if ($edge.LineStyle -eq -4142) { '-' } else { "$($edge.LineStyle)/$($edge.Weight)/$(Format-Rgb $edge.Color)/$(Read-Or { $edge.ThemeColor })/$(Read-Or { [math]::Round($edge.TintAndShade, 4) })" }
                } catch { '?' }
            }
            "    lines $($lines -join ' ')"
        }
    }
    foreach ($sheet in $book.Worksheets) {
        foreach ($list in $sheet.ListObjects) { "table $($list.Name)`t$($list.TableStyle.Name)" }
    }
}

# The formats of one style, the same for a table's and a PivotTable's.
function Set-Formats($style) {
    $whole = $style.TableStyleElements(0)
    # A dotted, a dashed, a thick and a double edge, and both inner lines.
    $whole.Borders(7).LineStyle = -4118; $whole.Borders(7).Color = 0x804020
    $whole.Borders(8).LineStyle = -4115; $whole.Borders(8).ThemeColor = 6
    $whole.Borders(9).LineStyle = 1; $whole.Borders(9).Weight = 4; $whole.Borders(9).Color = 0x202020
    $whole.Borders(10).LineStyle = -4119; $whole.Borders(10).ThemeColor = 5; $whole.Borders(10).TintAndShade = -0.25
    $whole.Borders(11).LineStyle = 1; $whole.Borders(11).Weight = 1; $whole.Borders(11).Color = 0x808080
    $whole.Borders(12).LineStyle = 4; $whole.Borders(12).ThemeColor = 7; $whole.Borders(12).TintAndShade = 0.4
    $head = $style.TableStyleElements(1)
    try { $head.Interior.Pattern = 4000; $head.Interior.Gradient.Degree = 90
        $head.Interior.Gradient.ColorStops.Clear()
        $a = $head.Interior.Gradient.ColorStops.Add(0); $a.ThemeColor = 1
        $b = $head.Interior.Gradient.ColorStops.Add(1); $b.ThemeColor = 5; $b.TintAndShade = 0.6
    } catch { "a gradient is refused in $($style.Name): $($_.Exception.Message)" }
    # The font after the fill: setting a gradient clears the element's font.
    $head.Font.Strikethrough = $true; $head.Font.ThemeColor = 5; $head.Font.TintAndShade = -0.5
    $total = $style.TableStyleElements(2)
    # xlPatternGray25 is -4124: the pattern in one colour over another.
    try { $total.Interior.Pattern = -4124; $total.Interior.PatternColor = 0x0000C0; $total.Interior.Color = 0xC0FFFF
    } catch { "a pattern is refused in $($style.Name): $($_.Exception.Message)" }
    $total.Font.Bold = $true; $total.Font.Underline = -4119
    $stripe = $style.TableStyleElements(5)
    try { $stripe.Interior.Pattern = 14; $stripe.Interior.PatternThemeColor = 6; $stripe.Interior.PatternTintAndShade = 0.4; $stripe.Interior.ThemeColor = 5; $stripe.Interior.TintAndShade = 0.8
    } catch { "a themed pattern is refused in $($style.Name): $($_.Exception.Message)" }
    $stripe.StripeSize = 3
    $stripe2 = $style.TableStyleElements(6)
    $stripe2.Font.Italic = $true; $stripe2.Font.Color = 0x008000; $stripe2.StripeSize = 2
    $cols = $style.TableStyleElements(7)
    $cols.Borders(7).LineStyle = 5; $cols.Borders(7).Color = 0x0000FF; $cols.StripeSize = 4
    try { $whole.NumberFormat = '0.00'; "an element takes a number format in $($style.Name)" } catch { "an element takes no number format in $($style.Name): $($_.Exception.Message)" }
}

$x = Start-OwnExcel -Seconds 240
try {
    if ($Check) {
        $book = $x.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        Show-Styles $book
        $book.Close($false)
        return
    }
    $Out = [IO.Path]::GetFullPath($Out)
    New-Item -ItemType Directory -Force $Out | Out-Null
    $book = $x.Workbooks.Add()
    $sheet = $book.Sheets(1)
    foreach ($c in 1..4) { $sheet.Cells(1, $c).Value2 = "h$c" }
    foreach ($r in 2..9) { foreach ($c in 1..4) { $sheet.Cells($r, $c).Value2 = $r * $c } }
    $list = $sheet.ListObjects.Add(1, $sheet.Range('A1:D9'), [Type]::Missing, 1)
    $list.ShowTotals = $true
    $rich = $book.TableStyles.Add('Rich')
    $rich.ShowAsAvailableTableStyle = $true
    $rich.ShowAsAvailablePivotTableStyle = $false
    Set-Formats $rich
    $list.TableStyle = 'Rich'
    $pivot = $book.TableStyles.Add('Rich Pivot')
    $pivot.ShowAsAvailableTableStyle = $false
    $pivot.ShowAsAvailablePivotTableStyle = $true
    Set-Formats $pivot
    # xlSubtotalRow1 is 16.
    $sub = $pivot.TableStyleElements(16)
    try { $sub.Interior.Pattern = -4124; $sub.Interior.PatternColor = 0xFF0000; $sub.Interior.Color = 0x00FFFF } catch { "a pattern is refused in a subtotal row" }
    $sub.Font.Strikethrough = $true; $sub.Font.ThemeColor = 10; $sub.Font.TintAndShade = 0.25
    $sheet.Range('A1').Select() | Out-Null
    Show-Styles $book
    $path = Join-Path $Out 'table-style-formats.xlsx'
    Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
    $book.SaveAs($path, 51)
    "wrote $path"
    $book.Close($false)
} finally {
    Stop-OwnExcel $x
    "excel pid $OwnExcelPid stopped"
}
