# Has Excel for Windows save the drawings of two workbooks of
# crates/zcel_io/tests/fixtures/excel-oracle as .ods, into
# crates/zcel_io/tests/fixtures/twins (or $Out), so that a test can load
# both and compare them:
#   shapes    every kind of shape Excel draws, fills, lines, connectors,
#             text and groups
#   pictures  crops, turns, outlines and shadows of pictures
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\twins")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$from = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$x = Start-OwnExcel -Seconds 600
try {
    $x.AutomationSecurity = 3
    foreach ($name in 'shapes', 'pictures') {
        $path = Join-Path $Out "$name.ods"
        if (Test-Path $path) { Remove-Item $path -Confirm:$false }
        $w = $x.Workbooks.Open((Join-Path $from "$name.xlsx"), 0, $true)
        $w.RemovePersonalInformation = $true
        $w.CheckCompatibility = $false
        $w.SaveAs($path, 60)
        $w.Close($false)
        $name
    }
} finally { Stop-OwnExcel $x }
