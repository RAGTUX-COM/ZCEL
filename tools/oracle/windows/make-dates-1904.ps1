# Has Excel for Windows calculate formulas with dates in a workbook that
# counts from 1904, into crates/zcel_core/tests/excel-oracle/dates-1904.txt,
# which tests/excel_calc.rs reads. The formulas are the file's own: each
# line is a formula, a tab and what Excel makes of it, text in quotes. A1:A3
# hold the 4, 5 and 6 March 2024.
#
#     pwsh tools/oracle/windows/make-dates-1904.ps1
param([string] $File = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\dates-1904.txt")
$ErrorActionPreference = 'Stop'
$File = [IO.Path]::GetFullPath($File)
. "$PSScriptRoot\own-excel.ps1"

$x = Start-OwnExcel -Seconds 180
try {
    $w = $x.Workbooks.Add()
    $w.Date1904 = $true
    # The 4, 5 and 6 March 2024.
    foreach ($i in 1..3) { $w.Sheets(1).Cells($i, 1).Value2 = 43892 + $i }
    $cell = $w.Sheets(1).Range('C1')
    $lines = foreach ($line in [IO.File]::ReadAllLines($File)) {
        if ($line.StartsWith('#')) { $line; continue }
        $formula = $line.Split("`t")[0]
        $cell.NumberFormat = 'General'
        $cell.Formula2 = $formula
        $cell.NumberFormat = 'General'
        $value = $cell.Value2
        # An error comes as a number of its own.
        if ($value -is [int]) { $value = $cell.Text }
        elseif ($value -is [bool]) { $value = "$value".ToUpperInvariant() }
        elseif ($value -is [string]) { $value = "`"$value`"" }
        "$formula`t" + [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:R}', $value)
    }
    $w.Close($false)
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllText($File, ($lines -join "`n") + "`n")
