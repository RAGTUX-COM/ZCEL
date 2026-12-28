# Has Excel for Windows save a workbook with the settings it keeps for all
# of it: precision as displayed, the R1C1 reference style and the 1904
# date system, as .xlsx, .xlsb, .xls and .ods, in
# crates/zcel_io/tests/fixtures/settings, which
# crates/zcel_io/tests/book_settings.rs reads.
#
#     pwsh tools/oracle/windows/make-book-settings.ps1
#
# A1 is 1.26 shown as 0.0, A2 1.26 in General, A3 their sum, and A4 the
# serial 45000 as a date.
param(
    [string] $Dir = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\settings",
    # On a desktop of its own, for a run beside a person at work.
    [switch] $PrivateDesktop
)
$ErrorActionPreference = 'Stop'
$Dir = [IO.Path]::GetFullPath($Dir)
New-Item -ItemType Directory -Force $Dir | Out-Null
. "$PSScriptRoot\own-excel.ps1"

$x = Start-OwnExcel -Seconds 180 -PrivateDesktop:$PrivateDesktop
$files = @()
try {
    # The style is Excel's own as well as the file's: it goes back.
    $style = $x.ReferenceStyle
    $kinds = [ordered]@{ xlsx = 51; xlsb = 50; xls = 56; ods = 60 }
    foreach ($kind in $kinds.Keys) {
        $wb = $x.Workbooks.Add()
        $wb.RemovePersonalInformation = $true
        $wb.CheckCompatibility = $false
        $s = $wb.Sheets(1)
        $s.Name = 'Data'
        $s.Range('A1').NumberFormat = '0.0'
        $s.Range('A1').Value2 = 1.26
        $s.Range('A2').Value2 = 1.26
        $s.Range('A3').Formula = '=A1+A2'
        $s.Range('A4').NumberFormat = 'yyyy-mm-dd'
        $s.Range('A4').Value2 = 45000
        $wb.PrecisionAsDisplayed = $true
        $wb.Date1904 = $true
        $x.ReferenceStyle = -4150
        $file = "$Dir\settings.$kind"
        if (Test-Path $file) { Remove-Item $file }
        $wb.SaveAs($file, $kinds[$kind])
        $wb.Close($false)
        $x.ReferenceStyle = $style
        $files += $file
    }
}
finally {
    try { $x.ReferenceStyle = $style } catch { }
    Stop-OwnExcel $x
}
python "$PSScriptRoot\scrub.py" @files
