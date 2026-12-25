# Makes digits.xlsx, .xlsb, .xls and .ods in the folder given: column B
# holds as constants the numbers the formulas of column A give, which have
# more digits than typing keeps, and C1 one that was typed. Prints what
# Excel reads back from each file, and what it reads from the same digits in
# a text file. Run scrub.py on the files before committing them.
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 180
function Get-Bits($v) { '{0:X16}' -f [BitConverter]::DoubleToInt64Bits($v) }
try {
    $w = $x.Workbooks.Add()
    $w.RemovePersonalInformation = $true
    $s = $w.Worksheets.Item(1)
    $formulas = '=1/3*3.1', '=0.1+0.2', '=SQRT(2)', '=-PI()*1E-200', '=2^60+12345', '=1/3*1E300', '=EXP(1)*1E10'
    for ($i = 1; $i -le $formulas.Count; $i++) {
        $s.Cells.Item($i, 1).Formula = $formulas[$i - 1]
        $s.Cells.Item($i, 2).Value2 = $s.Cells.Item($i, 1).Value2
    }
    $s.Range('C1').Formula = '0.6395900407788697'
    $kinds = [ordered]@{ xlsx = 51; xlsb = 50; xls = 56; ods = 60 }
    foreach ($kind in $kinds.Keys) { $w.SaveAs("$Folder\digits.$kind", $kinds[$kind]) }
    $w.Close($false)
    foreach ($kind in $kinds.Keys) {
        $w = $x.Workbooks.Open("$Folder\digits.$kind", 0, $true)
        $s = $w.Worksheets.Item(1)
        $bits = 1..$formulas.Count | ForEach-Object { Get-Bits $s.Cells.Item($_, 2).Value2 }
        "${kind}: $bits typed $(Get-Bits $s.Range('C1').Value2)"
        $w.Close($false)
    }
    $text = "$Folder\digits.csv"
    Set-Content $text "0.6395900407788697`n0.30000000000000004"
    $w = $x.Workbooks.Open($text, 0, $true)
    $s = $w.Worksheets.Item(1)
    "csv: $(Get-Bits $s.Range('A1').Value2) $(Get-Bits $s.Range('A2').Value2)"
    $w.Close($false)
    Remove-Item $text
}
finally { Stop-OwnExcel $x }
