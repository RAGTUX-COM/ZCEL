# Measures Excel's built-in themes and makes the theme fixtures:
#
#   pwsh tools/oracle/windows/make-themes.ps1 [-Out dir] [-Table file]
#
# -Table (default tools/themes/themes.tsv) is written with what Excel
# gives for every theme, colour set and font set installed with Office
# (the Document Themes folder beside EXCEL.EXE), each applied to a
# workbook through the object model (Workbook.ApplyTheme,
# ThemeColorScheme.Load, ThemeFontScheme.Load) and read back from the
# theme part of the workbook Excel then saves:
#
#   theme   file name   theme name   colour set name   12 colours   font set name   heading font   body font   effects name
#           (the first, "Office", is the theme of a new workbook)
#   colors  file name   colour set name   12 colours
#   fonts   file name   font set name   heading font   body font
#
# The colours are dark 1, light 1, dark 2, light 2, accents 1 to 6,
# hyperlink and followed hyperlink, as RRGGBB. tools/themes/generate.py
# makes zcel's table of themes from it. Only names and numbers are taken:
# no file of Office's is copied.
#
# In -Out (default crates/zcel_io/tests/fixtures/excel-oracle):
#   theme-src.xlsx    cells in theme colours and fonts, cell styles and a
#                     table, in the theme of a new workbook
#   theme-facet.xlsx  the same after Themes > Facet
#   theme-parts.xlsx  the same after Colors > Blue and Fonts > Arial
# Excel stamps the account's name in them: scrub them with scrub.py
# before committing. PowerShell 7 and Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Table = "$PSScriptRoot\..\..\themes\themes.tsv"
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
$Table = [IO.Path]::GetFullPath($Table)
New-Item -ItemType Directory -Force $Out, (Split-Path $Table) | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
. "$PSScriptRoot\own-excel.ps1"

# The theme part of a saved workbook.
function Read-ThemePart([string] $path) {
    $zip = [IO.Compression.ZipFile]::OpenRead($path)
    try {
        $entry = $zip.GetEntry('xl/theme/theme1.xml')
        $reader = New-Object IO.StreamReader($entry.Open())
        try { $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $zip.Dispose() }
}

function Get-Name([string] $xml, [string] $element) {
    if ($xml -match "<a:$element [^>]*name=`"([^`"]*)`"") { [Net.WebUtility]::HtmlDecode($Matches[1]) } else { '' }
}

function Get-Colors([string] $xml) {
    $scheme = [regex]::Match($xml, '<a:clrScheme .*?</a:clrScheme>', 'Singleline').Value
    $out = foreach ($tag in 'dk1', 'lt1', 'dk2', 'lt2', 'accent1', 'accent2', 'accent3', 'accent4', 'accent5', 'accent6', 'hlink', 'folHlink') {
        $inner = [regex]::Match($scheme, "<a:$tag>(.*?)</a:$tag>", 'Singleline').Groups[1].Value
        if ($inner -match 'lastClr="([0-9A-Fa-f]{6})"') { $Matches[1].ToUpper() }
        elseif ($inner -match 'srgbClr val="([0-9A-Fa-f]{6})"') { $Matches[1].ToUpper() }
        else { throw "no colour for $tag" }
    }
    $out -join ' '
}

function Get-Fonts([string] $xml) {
    $scheme = [regex]::Match($xml, '<a:fontScheme .*?</a:fontScheme>', 'Singleline').Value
    $major = [regex]::Match($scheme, '<a:majorFont>\s*<a:latin typeface="([^"]*)"').Groups[1].Value
    $minor = [regex]::Match($scheme, '<a:minorFont>\s*<a:latin typeface="([^"]*)"').Groups[1].Value
    "$major`t$minor"
}

$x = Start-OwnExcel -Seconds 900
try {
    $themes = Join-Path (Split-Path $x.Path) 'Document Themes 16'
    if (-not (Test-Path $themes)) { throw "no themes folder at $themes" }
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "zcel-themes-$PID"
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $lines = New-Object Collections.Generic.List[string]
    $n = 0
    # Saves the book and gives back its theme part.
    function Save-Part($book) {
        $script:n++
        # A copy: the book's own file stays open in Excel.
        if (-not $book.Path) { $book.SaveAs((Join-Path $scratch 'book.xlsx'), 51) }
        $path = Join-Path $scratch "t$($script:n).xlsx"
        $book.SaveCopyAs($path)
        Read-ThemePart $path
    }

    $book = $x.Workbooks.Add()
    # The theme of a new workbook, which is the gallery's Office: its body
    # font is not the one Office Theme.thmx gives.
    $xml = Save-Part $book
    $lines.Add((@('theme', 'Office', (Get-Name $xml 'theme'), (Get-Name $xml 'clrScheme'), (Get-Colors $xml),
                (Get-Name $xml 'fontScheme'), (Get-Fonts $xml), (Get-Name $xml 'fmtScheme')) -join "`t"))
    # A theme with a "-new" twin is the same theme under both names.
    foreach ($file in Get-ChildItem $themes -Filter *.thmx | Where-Object { $_.BaseName -notlike '*-new' } | Sort-Object Name) {
        $book.ApplyTheme($file.FullName)
        $xml = Save-Part $book
        $lines.Add((@('theme', $file.BaseName, (Get-Name $xml 'theme'), (Get-Name $xml 'clrScheme'), (Get-Colors $xml),
                    (Get-Name $xml 'fontScheme'), (Get-Fonts $xml), (Get-Name $xml 'fmtScheme')) -join "`t"))
    }
    foreach ($file in Get-ChildItem (Join-Path $themes 'Theme Colors') -Filter *.xml | Sort-Object Name) {
        $book.Theme.ThemeColorScheme.Load($file.FullName)
        $xml = Save-Part $book
        $lines.Add((@('colors', $file.BaseName, (Get-Name $xml 'clrScheme'), (Get-Colors $xml)) -join "`t"))
    }
    foreach ($file in Get-ChildItem (Join-Path $themes 'Theme Fonts') -Filter *.xml | Sort-Object Name) {
        $book.Theme.ThemeFontScheme.Load($file.FullName)
        $xml = Save-Part $book
        $lines.Add((@('fonts', $file.BaseName, (Get-Name $xml 'fontScheme'), (Get-Fonts $xml)) -join "`t"))
    }
    $book.Close($false)
    [IO.File]::WriteAllLines($Table, $lines)
    "wrote $Table ($($lines.Count) lines)"

    # The fixtures: one sheet in theme colours, saved in three themes.
    $book = $x.Workbooks.Add()
    $sheet = $book.Sheets(1)
    # xlThemeColor: Dark1 1, Light1 2, Dark2 3, Light2 4, Accent1..6 5..10,
    # Hyperlink 11, FollowedHyperlink 12.
    foreach ($i in 1..12) {
        $cell = $sheet.Cells($i, 1)
        $cell.Value2 = "theme $i"
        $cell.Interior.ThemeColor = $i
        $shaded = $sheet.Cells($i, 2)
        $shaded.Value2 = $i
        $shaded.Interior.ThemeColor = $i
        $shaded.Interior.TintAndShade = if ($i -le 2) { -0.25 } else { 0.4 }
        $shaded.Font.ThemeColor = 1 + ($i % 12)
        $lined = $sheet.Cells($i, 3)
        $lined.Borders(9).LineStyle = 1
        $lined.Borders(9).ThemeColor = $i
    }
    # Fonts: the theme's body and heading fonts, and one of the cell's own.
    $sheet.Range('E1').Value2 = 'body'
    $sheet.Range('E2').Value2 = 'heading'
    $sheet.Range('E2').Font.ThemeFont = 1
    $sheet.Range('E3').Value2 = 'own'
    $sheet.Range('E3').Font.Name = 'Georgia'
    $sheet.Range('E4').Value2 = 'plain red'
    $sheet.Range('E4').Font.Color = 255
    # Cell styles, which are in theme colours and fonts.
    $sheet.Range('G1').Value2 = 'Title'; $sheet.Range('G1').Style = 'Title'
    $sheet.Range('G2').Value2 = 'Heading 1'; $sheet.Range('G2').Style = 'Heading 1'
    $sheet.Range('G3').Value2 = 'Accent2'; $sheet.Range('G3').Style = 'Accent2'
    $sheet.Range('G4').Value2 = '40% - Accent5'; $sheet.Range('G4').Style = '40% - Accent5'
    # A table in a built-in style, and a rule with a format in a theme colour.
    $sheet.Range('I1').Value2 = 'a'; $sheet.Range('J1').Value2 = 'b'
    foreach ($r in 2..4) { $sheet.Cells($r, 9).Value2 = $r; $sheet.Cells($r, 10).Value2 = $r * 2 }
    $list = $sheet.ListObjects.Add(1, $sheet.Range('I1:J4'), [Type]::Missing, 1)
    $list.TableStyle = 'TableStyleMedium9'
    $rule = $sheet.Range('B1:B12').FormatConditions.Add(1, 5, '=6')
    $rule.Interior.ThemeColor = 6
    $rule.Font.ThemeColor = 2
    $sheet.Tab.ThemeColor = 7
    $sheet.Range('A1').Select() | Out-Null

    function Save-Fixture([string] $name) {
        $path = Join-Path $Out $name
        Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
        $book.SaveCopyAs($path)
        "wrote $path"
    }
    # SaveCopyAs wants a saved book.
    $book.SaveAs((Join-Path $scratch 'fixture.xlsx'), 51)
    Save-Fixture 'theme-src.xlsx'
    $book.ApplyTheme((Join-Path $themes 'Facet.thmx'))
    $book.Save()
    Save-Fixture 'theme-facet.xlsx'
    $book.ApplyTheme((Join-Path $themes 'Office Theme.thmx'))
    $book.Theme.ThemeColorScheme.Load((Join-Path $themes 'Theme Colors\Blue.xml'))
    $book.Theme.ThemeFontScheme.Load((Join-Path $themes 'Theme Fonts\Arial.xml'))
    $book.Save()
    Save-Fixture 'theme-parts.xlsx'
    $book.Close($false)
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
} finally {
    Stop-OwnExcel $x
}
