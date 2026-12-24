# Makes the fixtures that tell a reference to the theme from a value that
# only equals one, and prints what Excel says of each cell before and
# after another theme is applied:
#
#   pwsh tools/oracle/windows/make-theme-refs.ps1 [-Out dir]
#
# In -Out (default crates/zcel_io/tests/fixtures/excel-oracle):
#   theme-refs.xlsx        cells filled, written and lined in a theme
#                          colour and in the same colour by value; two
#                          theme colours that show the same (black, and
#                          black darkened); cells in the theme's fonts by
#                          reference and by name; two rules alike
#   theme-refs-facet.xlsx  the same after Themes > Facet: what named the
#                          theme has moved, what named a value has not
# Excel stamps the account's name in them: scrub them with scrub.py
# before committing. PowerShell 7 and Excel.
#
# With -Check file, nothing is made: the cells of that file are printed
# the same way, to compare a save of zcel's with the fixture.
#
# With -Runs file, nothing is made either: the font of each character of
# A1 in that file is printed where it changes (its name, whether it is a
# theme font, its colour), to see what Excel reads of rich text zcel
# wrote (`theme-runs-new.xlsx`, `theme-runs-facet.xlsx`).
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check,
    [string] $Runs
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

# A property that Excel refuses to give for a colour that names no theme.
function Get-Quiet([scriptblock] $read) {
    try { $v = & $read; if ($null -eq $v -or $v -is [DBNull]) { '-' } else { "$v" } } catch { '-' }
}

function Format-Rgb($v) {
    if ($null -eq $v -or $v -is [DBNull]) { return '-' }
    $n = [int] $v
    '{0:X2}{1:X2}{2:X2}' -f ($n -band 0xFF), (($n -shr 8) -band 0xFF), (($n -shr 16) -band 0xFF)
}

function Show-Cells($sheet, [string] $title) {
    "== $title"
    foreach ($address in 'A1', 'A2', 'A3', 'A4', 'A5', 'A6', 'A7', 'A8', 'A9', 'B1', 'B2', 'B3', 'B4', 'B5') {
        $cell = $sheet.Range($address)
        $in = $cell.Interior
        $font = $cell.Font
        $edge = $cell.Borders(9)
        $fill = if ($in.ColorIndex -eq -4142) { '-' } else {
            "$(Format-Rgb $in.Color) theme=$(Get-Quiet { $in.ThemeColor }) tint=$(Get-Quiet { [math]::Round($in.TintAndShade, 4) })"
        }
        $line = if ($edge.LineStyle -eq -4142) { '-' } else {
            "$(Format-Rgb $edge.Color) theme=$(Get-Quiet { $edge.ThemeColor })"
        }
        "$address`tfill $fill`tfont $(Format-Rgb $font.Color) theme=$(Get-Quiet { $font.ThemeColor }) tint=$(Get-Quiet { [math]::Round($font.TintAndShade, 4) })" +
            "`t$($font.Name) themeFont=$(Get-Quiet { $font.ThemeFont })`tline $line"
    }
    $n = 0
    foreach ($rule in $sheet.Range('D1:D4').FormatConditions) {
        $n++
        "rule $n`tfill $(Format-Rgb $rule.Interior.Color) theme=$(Get-Quiet { $rule.Interior.ThemeColor })"
    }
    "tab`t$(Format-Rgb $sheet.Tab.Color) theme=$(Get-Quiet { $sheet.Tab.ThemeColor })"
    "rows`t$($sheet.StandardHeight)"
}

$x = Start-OwnExcel -Seconds 240
try {
    if ($Runs) {
        $book = $x.Workbooks.Open([IO.Path]::GetFullPath($Runs), 0, $true)
        $cell = $book.Sheets(1).Range('A1')
        # As the file has them, then under Ion given by Excel, which
        # moves the runs that name a theme font and no other.
        $ion = Join-Path (Join-Path (Split-Path $x.Path) 'Document Themes 16') 'Ion.thmx'
        foreach ($title in (Split-Path -Leaf $Runs), 'given Ion by Excel') {
            "== ${title}: $($cell.Value2)"
            $last = ''
            foreach ($i in 1..([string] $cell.Value2).Length) {
                $font = $cell.Characters($i, 1).Font
                $says = "$($font.Name) themeFont=$(Get-Quiet { $font.ThemeFont }) color $(Format-Rgb $font.Color) theme=$(Get-Quiet { $font.ThemeColor })"
                if ($says -ne $last) { "from $i`t$says"; $last = $says }
            }
            "theme fonts`t$($book.Theme.ThemeFontScheme.MajorFont(1).Name), $($book.Theme.ThemeFontScheme.MinorFont(1).Name)"
            $book.ApplyTheme($ion)
        }
        $book.Close($false)
        return
    }
    if ($Check) {
        $book = $x.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        Show-Cells $book.Sheets(1) (Split-Path -Leaf $Check)
        $book.Close($false)
        return
    }
    $Out = [IO.Path]::GetFullPath($Out)
    New-Item -ItemType Directory -Force $Out | Out-Null
    $themes = Join-Path (Split-Path $x.Path) 'Document Themes 16'
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "zcel-theme-refs-$PID"
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $book = $x.Workbooks.Add()
    $sheet = $book.Sheets(1)
    foreach ($r in 1..9) { $sheet.Cells($r, 1).Value2 = "a$r" }
    foreach ($r in 1..5) { $sheet.Cells($r, 2).Value2 = "b$r" }
    # A fill in accent 1 by reference, and in the colour that is by value.
    $sheet.Range('A1').Interior.ThemeColor = 5
    $sheet.Range('A2').Interior.Color = $sheet.Range('A1').Interior.Color
    # The window's background by reference, and white.
    $sheet.Range('A3').Interior.ThemeColor = 1
    $sheet.Range('A4').Interior.Color = 0xFFFFFF
    # Text 1, text 1 darkened by half (black still), and black.
    $sheet.Range('A5').Font.ThemeColor = 2
    $sheet.Range('A6').Font.ThemeColor = 2
    $sheet.Range('A6').Font.TintAndShade = -0.5
    $sheet.Range('A7').Font.Color = 0
    # A line in accent 2 by reference and by value.
    $sheet.Range('A8').Borders(9).LineStyle = 1
    $sheet.Range('A8').Borders(9).ThemeColor = 6
    $sheet.Range('A9').Borders(9).LineStyle = 1
    $sheet.Range('A9').Borders(9).Color = $sheet.Range('A8').Borders(9).Color
    # The body font by reference and by name, the heading font likewise,
    # and a cell nobody touched.
    $body = $sheet.Range('B5').Font.Name
    $sheet.Range('B1').Font.ThemeFont = 2
    # Excel takes a font named as the cell's is for no change: by way of
    # another font, the name is the cell's own.
    $sheet.Range('B2').Font.Name = 'Arial'
    $sheet.Range('B2').Font.Name = $body
    $sheet.Range('B3').Font.ThemeFont = 1
    $sheet.Range('B4').Font.Name = $sheet.Range('B3').Font.Name
    # Two rules filling in accent 1, by reference and by value.
    foreach ($r in 1..4) { $sheet.Cells($r, 4).Value2 = $r }
    $rule = $sheet.Range('D1:D4').FormatConditions.Add(1, 5, '=3')
    $rule.Interior.ThemeColor = 5
    $rule = $sheet.Range('D1:D4').FormatConditions.Add(1, 6, '=2')
    $rule.Interior.Color = $sheet.Range('A1').Interior.Color
    $sheet.Tab.Color = $sheet.Range('A1').Interior.Color
    $sheet.Range('A1').Select() | Out-Null

    function Save-Fixture([string] $name) {
        $path = Join-Path $Out $name
        Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
        $book.SaveCopyAs($path)
        "wrote $path"
    }
    $book.SaveAs((Join-Path $scratch 'fixture.xlsx'), 51)
    Show-Cells $sheet 'as made'
    Save-Fixture 'theme-refs.xlsx'
    $book.ApplyTheme((Join-Path $themes 'Facet.thmx'))
    $book.Save()
    Show-Cells $sheet 'after Facet'
    Save-Fixture 'theme-refs-facet.xlsx'
    $book.Close($false)
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
} finally {
    Stop-OwnExcel $x
    "excel pid $OwnExcelPid stopped"
}
