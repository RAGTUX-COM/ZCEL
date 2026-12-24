# Has Excel for Windows make the encrypted workbooks of
# crates/zcel_io/tests/fixtures/encrypted (or $Out), or with -Check opens
# zcel's encrypted saves in $Check, whose passwords are in passwords*.txt
# beside them (UTF-8, `file<TAB>password` a line).
#
# An encrypted file cannot be scrubbed afterwards, so nothing personal may
# go in: RemovePersonalInformation is set before the first save, and the
# tests decrypt each fixture and look for what Excel stamps. The passwords
# are dummies. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\encrypted",
    [string] $Check
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$x = Start-OwnExcel -Seconds 600
try {
    if ($Check) {
        $bad = 0
        $lines = Get-ChildItem "$Check\passwords*.txt" | ForEach-Object { [IO.File]::ReadAllLines($_.FullName) }
        foreach ($line in $lines) {
            $file, $password = $line -split "`t", 2
            $path = [IO.Path]::GetFullPath("$Check\$file")
            # A wrong password first: it must be refused.
            try {
                $w = $x.Workbooks.Open($path, 0, $true, [Type]::Missing, 'zcel-wrong')
                "BAD     $file opened with a wrong password"; $bad++
                $w.Close($false)
            } catch { $refused = $_.Exception.Message }
            try {
                $w = $x.Workbooks.Open($path, 0, $true, [Type]::Missing, $password)
                $s = $w.Sheets(1)
                'OPENED  {0}  A1={1}  rows={2}  HasPassword={3}  {4} {5} {6}' -f $file, $s.Range('A1').Value2,
                    $s.UsedRange.Rows.Count, $w.HasPassword, $w.PasswordEncryptionProvider,
                    $w.PasswordEncryptionAlgorithm, $w.PasswordEncryptionKeyLength
                $w.Close($false)
            } catch { "FAILED  $file  $($_.Exception.Message)"; $bad++ }
        }
        "refusal: $refused"
        "$bad failed"
        return
    }
    $Out = [IO.Path]::GetFullPath($Out)
    New-Item -ItemType Directory -Force $Out | Out-Null
    function Save([string] $name, [string] $password, [int] $rows, [int] $format = 51) {
        $w = $x.Workbooks.Add()
        $w.RemovePersonalInformation = $true
        $s = $w.Sheets(1); $s.Name = 'Secret'
        $s.Range('A1').Value2 = 'locked away'
        $s.Range('B1').Formula = '=6*7'
        $s.Range('A1').Font.Bold = $true
        if ($rows) {
            $s.Range("A2:C$rows").Formula = '=ROW()*COLUMN()+0.123456789'
            $s.Range("A2:C$rows").Value2 = $s.Range("A2:C$rows").Value2
        }
        $path = Join-Path $Out $name
        if (Test-Path $path) { Remove-Item $path -Confirm:$false }
        $w.SaveAs($path, $format, $password)
        $w.Close($false)
        $name
    }
    Save 'ascii.xlsx' 'zcel-test-1' 0
    Save 'one-character.xlsx' 'z' 0
    Save 'non-ascii.xlsx' "z$([char]0xE7)el-$([char]0x30C6)$([char]0x30B9)$([char]0x30C8)-$([char]::ConvertFromUtf32(0x1F511))" 0
    Save 'longest.xlsx' ('zcel-' * 51) 0
    Save 'many-segments.xlsx' 'zcel-test-1' 6000
    Save 'binary.xlsb' 'zcel-test-1' 0 50
} finally { Stop-OwnExcel $x }
