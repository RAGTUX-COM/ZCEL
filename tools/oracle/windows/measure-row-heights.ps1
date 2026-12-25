# Measures the height Excel gives a row nobody resized under each body
# font of its themes and font pairs, and under a few fonts at sizes from
# 8 to 20, into tools/themes/row-heights.tsv:
#
#   pwsh tools/oracle/windows/measure-row-heights.ps1
#
# The first line is the screen's dots per inch, which the heights depend
# on: Excel makes a row a whole number of the screen's pixels. A `theme`
# or `fonts` line has the name, the Normal style's font and size,
# Worksheet.StandardHeight, a row's Height, StandardWidth, a column's
# Width and the `sheetFormatPr` Excel saves; a `size` line has a font, a
# size, StandardHeight and StandardWidth.
#
# With -BySize, measures instead 23 fonts at 30 sizes from 6 to 72 into
# tools/themes/row-heights-by-size.tsv, each a `size` line of a font, a
# size and a row's Height, which is not rounded as StandardHeight is:
#
#   pwsh tools/oracle/windows/measure-row-heights.ps1 -BySize
#
# tools/themes/font-lines.py then lists what the tables of those fonts
# say of a line at the measured sizes (tools/themes/font-lines.tsv),
# which the rule for a row's height is tested over.
#
# The Excel is our own, hidden, closed by its process id; a watchdog ends
# it if the script is stopped. Nothing of the workbook is kept.
param(
    [string] $Out,
    [string] $PidFile,
    [switch] $BySize
)
if (-not $Out) {
    $Out = "$PSScriptRoot\..\..\themes\" + $(if ($BySize) { 'row-heights-by-size.tsv' } else { 'row-heights.tsv' })
}
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.Drawing
$x = Start-OwnExcel -Seconds 600
try {
    if ($PidFile) { Set-Content $PidFile $OwnExcelPid }
    $lines = New-Object Collections.Generic.List[string]
    $g = [Drawing.Graphics]::FromHwnd([IntPtr]::Zero); $lines.Add("dpi`t$($g.DpiY)"); $g.Dispose()
    if ($BySize) {
        $book = $x.Workbooks.Add()
        $sheet = $book.Sheets(1)
        $fonts = 'Arial', 'Times New Roman', 'Constantia', 'Cambria', 'Calibri', 'Candara', 'Palatino Linotype', 'Century Gothic', 'Century Schoolbook', 'Verdana', 'Franklin Gothic Book', 'Corbel', 'Trebuchet MS', 'Garamond', 'Georgia', 'Gill Sans MT', 'Rockwell', 'Tw Cen MT', 'Goudy Old Style', 'Tahoma', 'Consolas', 'Segoe UI', 'Courier New'
        $sizes = 6, 7, 8, 9, 10, 10.5, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 24, 26, 28, 30, 32, 36, 40, 44, 48, 54, 60, 66, 72
        foreach ($name in $fonts) {
            foreach ($size in $sizes) {
                $book.Styles('Normal').Font.Name = $name
                $book.Styles('Normal').Font.Size = [double] $size
                $lines.Add((@('size', $book.Styles('Normal').Font.Name, $size, $sheet.Rows(1).Height) -join "`t"))
            }
        }
        $book.Close($false)
        [IO.File]::WriteAllLines($Out, $lines)
        "wrote $($lines.Count)"
        return
    }
    $themes = Join-Path (Split-Path $x.Path) 'Document Themes 16'
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "zcel-row-heights-$PID"
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $book = $x.Workbooks.Add()
    $book.SaveAs((Join-Path $scratch 'book.xlsx'), 51)
    $sheet = $book.Sheets(1)
    $n = 0
    function Row([string] $kind, [string] $name) {
        $script:n++
        $path = Join-Path $scratch "t$($script:n).xlsx"
        $book.SaveCopyAs($path)
        $zip = [IO.Compression.ZipFile]::OpenRead($path)
        try {
            $r = New-Object IO.StreamReader($zip.GetEntry('xl/worksheets/sheet1.xml').Open()); $xml = $r.ReadToEnd(); $r.Dispose()
        } finally { $zip.Dispose() }
        $fmt = [regex]::Match($xml, '<sheetFormatPr[^>]*>').Value
        $font = $book.Styles('Normal').Font
        $lines.Add((@($kind, $name, $font.Name, $font.Size, $sheet.StandardHeight, $sheet.Rows(1).Height, $sheet.StandardWidth, $sheet.Columns(1).Width, $fmt) -join "`t"))
    }
    Row 'theme' 'Office'
    foreach ($file in Get-ChildItem (Join-Path $themes 'Theme Fonts') -Filter *.xml | Sort-Object Name) {
        $book.Theme.ThemeFontScheme.Load($file.FullName)
        Row 'fonts' $file.BaseName
    }
    foreach ($file in Get-ChildItem $themes -Filter *.thmx | Where-Object { $_.BaseName -notlike '*-new' } | Sort-Object Name) {
        $book.ApplyTheme($file.FullName)
        Row 'theme' $file.BaseName
    }
    # Sizes of a few fonts through the Normal style, for the rule.
    foreach ($name in 'Calibri', 'Arial', 'Trebuchet MS', 'Times New Roman', 'Aptos Narrow', 'Cambria', 'Verdana', 'Georgia') {
        foreach ($size in 8, 9, 10, 11, 12, 14, 16, 18, 20) {
            $book.Styles('Normal').Font.Name = $name
            $book.Styles('Normal').Font.Size = $size
            $lines.Add((@('size', $name, $size, $sheet.StandardHeight, $sheet.StandardWidth) -join "`t"))
        }
    }
    $book.Close($false)
    [IO.File]::WriteAllLines($Out, $lines)
    Remove-Item -Recurse -Force $scratch
    "wrote $($lines.Count)"
} finally { Stop-OwnExcel $x }
