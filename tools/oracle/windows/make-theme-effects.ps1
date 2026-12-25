# Measures what Excel writes into the theme part for each of its effect
# sets, font sets and themes installed with it:
#
#   pwsh tools/oracle/windows/make-theme-effects.ps1 [-Out dir]
#
# -Out (a scratch folder, not the repository) is written with:
#   effects-<name>.xml   the theme part after Page Layout > Effects > name
#                        (ThemeEffectScheme.Load) in a new workbook
#   theme-<name>.xml     the theme part after Themes > name (ApplyTheme)
#   fonts-<name>.xml     the theme part after Fonts > name
#                        (ThemeFontScheme.Load)
#   custom-colors.xml    what ThemeColorScheme.Save writes, which is the
#   custom-fonts.xml     format of the files custom sets are kept in
#   media.txt            the pictures and relationships beside each part,
#                        by name and size: their bytes are not kept
#
# tools/themes/parts.py makes crates/zcel_io/src/theme/parts.tsv from it.
# No file of Office's is copied. PowerShell 7 and Excel.
#
#   pwsh tools/oracle/windows/make-theme-effects.ps1 -Check dir
#
# opens the files write_files_for_excel (crates/zcel_io/tests/themes.rs)
# put in dir and prints what Excel reads: a workbook that Excel would
# repair fails to open here, and zcel's theme, colour and font files are
# loaded into a new workbook.
param([string] $Out, [string] $Check)
$ErrorActionPreference = 'Stop'
if ($Check) {
    . "$PSScriptRoot\own-excel.ps1"
    $x = Start-OwnExcel -Seconds 600
    try {
        function Show-Theme([string] $name, $book) {
            $t = $book.Theme
            $c = $t.ThemeColorScheme.Colors(5).RGB
            $rgb = '{0:X2}{1:X2}{2:X2}' -f ($c -band 255), ($c -shr 8 -band 255), ($c -shr 16 -band 255)
            "$name`taccent 1 $rgb`t$($t.ThemeFontScheme.MajorFont.Item(1).Name)`t$($t.ThemeFontScheme.MinorFont.Item(1).Name)"
        }
        foreach ($file in Get-ChildItem $Check -Filter *.xlsx | Sort-Object Name) {
            # CorruptLoad 0 (xlNormalLoad): with alerts off a file in need
            # of repair is an error.
            $book = $x.Workbooks.Open($file.FullName, 0, $true)
            Show-Theme $file.BaseName $book
            $book.Close($false)
        }
        $book = $x.Workbooks.Add()
        foreach ($file in Get-ChildItem $Check -Filter *.thmx) {
            $book.ApplyTheme($file.FullName)
            Show-Theme $file.Name $book
        }
        $book.ApplyTheme((Join-Path (Split-Path $x.Path) 'Document Themes 16\Facet.thmx'))
        foreach ($file in Get-ChildItem $Check -Filter *.xml) {
            if ($file.Name -like 'Colors*') { $book.Theme.ThemeColorScheme.Load($file.FullName) }
            else { $book.Theme.ThemeFontScheme.Load($file.FullName) }
            Show-Theme $file.Name $book
        }
    } finally {
        Stop-OwnExcel $x
    }
    return
}
if (-not $Out) { throw 'say where with -Out' }
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
. "$PSScriptRoot\own-excel.ps1"

$x = Start-OwnExcel -Seconds 900
try {
    $themes = Join-Path (Split-Path $x.Path) 'Document Themes 16'
    $scratch = Join-Path $Out 'books'
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $media = New-Object Collections.Generic.List[string]

    function Save-Part($book, [string] $name) {
        $path = Join-Path $scratch "$name.xlsx"
        Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
        $book.SaveCopyAs($path)
        $zip = [IO.Compression.ZipFile]::OpenRead($path)
        try {
            foreach ($entry in $zip.Entries) {
                if ($entry.FullName -eq 'xl/theme/theme1.xml') {
                    $reader = New-Object IO.StreamReader($entry.Open())
                    try { [IO.File]::WriteAllText((Join-Path $Out "$name.xml"), $reader.ReadToEnd()) } finally { $reader.Dispose() }
                } elseif ($entry.FullName -like 'xl/theme/*' -or $entry.FullName -like 'xl/media/*') {
                    $media.Add("$name`t$($entry.FullName)`t$($entry.Length)")
                }
            }
        } finally { $zip.Dispose() }
        Remove-Item -LiteralPath $path
    }

    $book = $x.Workbooks.Add()
    $book.SaveAs((Join-Path $scratch 'book.xlsx'), 51)
    Save-Part $book 'theme-new'
    $book.Theme.ThemeColorScheme.Save((Join-Path $Out 'custom-colors.xml'))
    $book.Theme.ThemeFontScheme.Save((Join-Path $Out 'custom-fonts.xml'))
    foreach ($file in Get-ChildItem (Join-Path $themes 'Theme Effects') -Filter *.eftx | Sort-Object Name) {
        $book.Theme.ThemeEffectScheme.Load($file.FullName)
        Save-Part $book "effects-$($file.BaseName)"
    }
    foreach ($file in Get-ChildItem (Join-Path $themes 'Theme Fonts') -Filter *.xml | Sort-Object Name) {
        $book.Theme.ThemeFontScheme.Load($file.FullName)
        Save-Part $book "fonts-$($file.BaseName)"
    }
    foreach ($file in Get-ChildItem $themes -Filter *.thmx | Where-Object { $_.BaseName -notlike '*-new' } | Sort-Object Name) {
        $book.ApplyTheme($file.FullName)
        Save-Part $book "theme-$($file.BaseName)"
    }
    $book.Close($false)
    [IO.File]::WriteAllLines((Join-Path $Out 'media.txt'), $media)
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
} finally {
    Stop-OwnExcel $x
}
