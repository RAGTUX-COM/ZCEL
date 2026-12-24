# Makes embedded.xlsx: a text file embedded in a sheet as an icon (Insert >
# Object > Create from File), which Excel keeps with a picture of itself, a
# metafile.
#
#   pwsh tools/oracle/windows/make-embedded.ps1 [-Out file]
#
# The picture Windows makes holds its own icon, and the object the path the
# file came from. Neither is kept: the picture is replaced by our chart.emf
# (make-metafiles.ps1), and the paths by as many letters.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles\embedded.xlsx")
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
$temp = Join-Path ([IO.Path]::GetTempPath()) "zcel-embedded-$PID"
[void] (New-Item -ItemType Directory $temp)
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 120
try {
    [IO.File]::WriteAllText("$temp\notes.txt", 'Notes for the team')
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $s.Range('A1').Value2 = 'An embedded text file'
    $none = [Type]::Missing
    [void] $s.OLEObjects().Add($none, "$temp\notes.txt", $false, $true, $none, $none, 'Notes', 60, 45, 240, 180)
    $wb.RemovePersonalInformation = $true
    $wb.SaveAs("$temp\embedded.xlsx", 51)
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open("$temp\embedded.xlsx", 'Update')
try {
    foreach ($name in @($zip.Entries.FullName | Where-Object { $_ -match '\.emf$|/oleObject\d+\.bin$|/printerSettings\d+\.bin$' })) {
        $entry = $zip.GetEntry($name)
        $read = $entry.Open(); $all = [IO.MemoryStream]::new(); $read.CopyTo($all); $read.Dispose()
        $bytes = $all.ToArray()
        if ($name -like '*.emf') {
            $bytes = [IO.File]::ReadAllBytes("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles\chart.emf")
        } else {
            # A byte to a letter, so that places stay what they are.
            $latin = [Text.Encoding]::Latin1
            $fill = { param($m) 'x' * $m.Length }
            $text = [regex]::Replace($latin.GetString($bytes), '(?i)[a-z]:\\[\x20-\x7e]+', $fill)
            $text = [regex]::Replace($text, '(?i)[a-z]\0:\0\\\0([\x20-\x7e]\0)+', { param($m) "x`0" * ($m.Length / 2) })
            $bytes = $latin.GetBytes($text)
        }
        $entry.Delete()
        $write = $zip.CreateEntry($name).Open(); $write.Write($bytes, 0, $bytes.Length); $write.Dispose()
    }
} finally { $zip.Dispose() }
Move-Item "$temp\embedded.xlsx" $Out -Force
Remove-Item $temp -Recurse -Force -Confirm:$false
python "$PSScriptRoot\scrub.py" $Out
