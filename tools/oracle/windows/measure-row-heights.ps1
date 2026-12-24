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
# The Excel is our own, hidden, closed by its process id; a watchdog ends
# it if the script is stopped. Nothing of the workbook is kept.
param(
    [string] $Out = "$PSScriptRoot\..\..\themes\row-heights.tsv",
    [string] $PidFile
)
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
} finally { Stop-OwnExcel }
