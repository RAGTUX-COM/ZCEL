# Has Excel for Windows make theme-office-2013.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): a new book given
# the Office 2013 - 2022 theme (Workbook.ApplyTheme with the theme file
# Office installs), which is the theme zcel draws a new book in, with A1
# filled in its first accent. Excel 365's own new book is in the 2023
# Office theme (Aptos Narrow, accent 1 #156082); this prints both, so the
# difference shows. Scrub with scrub.py before committing. PowerShell 7
# and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    function Show($what) {
        $font = $wb.Styles.Item('Normal').Font
        $accent = $wb.Theme.ThemeColorScheme.Colors(5).RGB
        $rgb = '{0:X2}{1:X2}{2:X2}' -f ($accent -band 0xFF), (($accent -shr 8) -band 0xFF), ($accent -shr 16)
        "${what}: Normal $($font.Name) $($font.Size), accent 1 #$rgb"
    }
    Show 'Excel''s new book'
    $wb.ApplyTheme($Theme)
    Show 'Office 2013 - 2022'
    $a1 = $wb.Sheets(1).Range('A1')
    $a1.Value2 = 'Accent 1'
    $a1.Interior.ThemeColor = 5
    $wb.SaveAs("$Out\theme-office-2013.xlsx", 51)
    $wb.Close($false)
} finally {
    $x.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
}
