# Has Excel for Windows save three workbooks as .xlsx and .xlsb into
# crates/zcel_io/tests/fixtures/xlsb (or $Out), so that a test can compare
# what zcel holds of the one and the other:
#   guides       the phonetic guides of excel-oracle/phonetic.xlsx, and a
#                sheet with none whose own are said to look otherwise
#   views        the custom views of excel-oracle/views.xlsx, with more of a
#                split sheet, one shown by its pages, and a chart sheet
#   consolidated sheets that remember how they were consolidated
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\xlsb")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$from = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$missing = [Type]::Missing

function Save-Both($w, [string] $name) {
    $w.RemovePersonalInformation = $true
    $w.CheckCompatibility = $false
    $w.SaveAs("$Out\$name.xlsx", 51)
    $w.SaveAs("$Out\$name.xlsb", 50)
    $w.Close($false)
    "$name"
}

$x = Start-OwnExcel -Seconds 600
try {
    $x.AutomationSecurity = 3
    $w = $x.Workbooks.Open("$from\phonetic.xlsx", 0, $true)
    $s = $w.Sheets.Add($missing, $w.Sheets($w.Sheets.Count))
    $s.Range('A1').Value2 = 'none'
    $s.Range('A1').Phonetic.CharacterType = 0
    $s.Range('A1').Phonetic.Alignment = 3
    Save-Both $w 'guides'

    $w = $x.Workbooks.Open("$from\views.xlsx", 0, $true)
    $s = $w.Sheets('Three')
    $s.Visible = -1
    $s.Activate()
    $s.Range('A1:B2').Value2 = 3
    [void] $s.Range('D9').Select()
    $window = $x.ActiveWindow
    $window.SplitColumn = 2
    $window.SplitRow = 3
    $window.GridlineColorIndex = 5
    $window.DisplayOutline = $false
    [void] $s.HPageBreaks.Add($s.Range('A6'))
    [void] $s.VPageBreaks.Add($s.Range('C1'))
    $s.PageSetup.CenterHorizontally = $true
    $s.PageSetup.CenterVertically = $true
    $s.PageSetup.PrintHeadings = $true
    $s.PageSetup.Zoom = $false
    $s.PageSetup.FitToPagesWide = 2
    $s.PageSetup.FitToPagesTall = 1
    $chart = $w.Charts.Add($missing, $w.Sheets($w.Sheets.Count))
    $chart.SetSourceData($s.Range('A1:B2'))
    $chart.Name = 'Chart'
    $chart.PageSetup.Orientation = 1
    $window.DisplayWorkbookTabs = $true
    $window.TabRatio = 0.4
    [void] $w.CustomViews.Add('Split', $true, $true)
    $w.Sheets('Two it').Activate()
    $window.DisplayWorkbookTabs = $false
    $window.DisplayHorizontalScrollBar = $false
    $window.DisplayVerticalScrollBar = $false
    $s.Visible = 2
    $chart.Visible = 0
    [void] $w.CustomViews.Add('Bare & <hidden>', $false, $false)
    $s.Visible = -1
    $s.Activate()
    $window.View = 2
    [void] $w.CustomViews.Add('Breaks', $true, $false)
    $window.View = 3
    [void] $w.CustomViews.Add('Pages', $false, $true)
    Save-Both $w 'views'

    $w = $x.Workbooks.Add()
    $s = $w.Sheets(1)
    $s.Name = "Da'ta 1"
    $s.Range('A1:C3').Value2 = 2
    $s.Range('A1').Value2 = 'k'
    $s.Range('B1').Value2 = 'x'
    [void] $w.Names.Add('Src', "='Da''ta 1'!`$A`$1:`$B`$3")
    $functions = -4157, -4112, -4106, -4136, -4139, -4149, -4113, -4155, -4156, -4164, -4165
    for ($i = 0; $i -lt $functions.Count; $i++) {
        $s = $w.Sheets.Add($missing, $w.Sheets($w.Sheets.Count))
        $s.Name = "By $i"
        $from = @('Src')
        if ($i % 3 -eq 1) { $from += "'Da''ta 1'!R1C1:R3C3" }
        [void] $s.Range('B2').Consolidate($from, $functions[$i], [bool]($i % 2), ($i -in 2, 3, 6, 7, 10), ($i -eq 4))
    }
    Save-Both $w 'consolidated'
} finally { Stop-OwnExcel $x }
