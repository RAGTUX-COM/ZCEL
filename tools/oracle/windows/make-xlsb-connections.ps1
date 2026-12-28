# Has Excel for Windows save the workbooks make-xlsb-connections.py writes,
# with connections, query tables and a PivotTable of a connection, as .xlsx
# and .xlsb into crates/zcel_io/tests/fixtures/xlsb (or $Out), so that a
# test can compare what zcel holds of the one and the other. Their sources
# are at names kept for examples: nothing is asked for or sent.
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7, Python and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\xlsb")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$from = Join-Path ([IO.Path]::GetTempPath()) "zcel-connections-$PID"
python "$PSScriptRoot\make-xlsb-connections.py" $from
if ($LASTEXITCODE) { throw 'the sources could not be written' }

$x = Start-OwnExcel -Seconds 300
try {
    $x.AutomationSecurity = 3
    foreach ($name in 'connections', 'connection-pivot') {
        $w = $x.Workbooks.Open("$from\$name.xlsx", 0, $true)
        $w.RemovePersonalInformation = $true
        $w.CheckCompatibility = $false
        $w.SaveAs("$Out\$name.xlsx", 51)
        $w.SaveAs("$Out\$name.xlsb", 50)
        $w.Close($false)
        "$name"
    }
} finally {
    $w = $null
    Stop-OwnExcel $x
    Remove-Item -Recurse -Force $from
}
