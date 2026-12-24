# Opens each workbook in a hidden Excel of its own and lists, for each
# sheet, whether Excel shows it from right to left
# (Worksheet.DisplayRightToLeft): one line a sheet, "file<TAB>sheet<TAB>
# rightToLeft True|False". Run open-check.ps1 on the files first: this one
# opens them with alerts off.
# Usage: dump-direction.ps1 file1.xlsx ...
param([Parameter(ValueFromRemainingArguments)] [string[]] $Files)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
Write-Host "excel pid $OwnExcelPid"
try {
    foreach ($f in $Files) {
        $path = (Resolve-Path $f).Path
        $b = $x.Workbooks.Open($path, 0, $true)
        foreach ($s in $b.Worksheets) {
            "$(Split-Path $path -Leaf)`t$($s.Name)`trightToLeft $($s.DisplayRightToLeft)"
        }
        $b.Close($false)
    }
} finally {
    Stop-OwnExcel $x
}
