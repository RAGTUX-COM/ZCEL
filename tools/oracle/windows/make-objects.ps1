# Makes objects.xlsx: the embedded text file of embedded.xlsx
# (make-embedded.ps1), two ActiveX check boxes (add-activex.py) and a form
# control, all on one sheet, as Excel saves them.
#
#   pwsh tools/oracle/windows/make-objects.ps1 [-Out file] [-Acts dir]
#
# -Acts also saves it there after each thing a user does to the first of
# each kind: moved, sized, deleted, and on a copy of the sheet; to read what
# Excel writes then. Those are not fixtures.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles\objects.xlsx",
    [string] $Acts
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
$temp = Join-Path ([IO.Path]::GetTempPath()) "zcel-objects-$PID"
[void] (New-Item -ItemType Directory $temp)
python "$PSScriptRoot\add-activex.py" "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles\embedded.xlsx" "$temp\with.xlsx"
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 180
try {
    $wb = $x.Workbooks.Open("$temp\with.xlsx")
    $box = $wb.Sheets(1).CheckBoxes().Add(300, 150, 100, 20)
    $box.Name = 'Check Box 1'
    $wb.RemovePersonalInformation = $true
    $wb.SaveAs("$temp\objects.xlsx", 51)
    $wb.Close($false)
    if ($Acts) {
        $names = 'Object 1', 'CheckBox1'
        $all = @{
            moved   = { param($s) foreach ($n in $names) { $o = $s.Shapes($n); $o.Left += 96; $o.Top += 60 } }
            sized   = { param($s) foreach ($n in $names) { $o = $s.Shapes($n); $o.LockAspectRatio = 0; $o.Width = 150; $o.Height = 90 } }
            deleted = { param($s) foreach ($n in $names) { $s.Shapes($n).Delete() } }
            copied  = { param($s) $s.Copy([Type]::Missing, $s) }
        }
        foreach ($act in $all.Keys) {
            $wb = $x.Workbooks.Open("$temp\objects.xlsx")
            & $all[$act] $wb.Sheets(1)
            $wb.SaveAs("$([IO.Path]::GetFullPath($Acts))\$act.xlsx", 51)
            $wb.Close($false)
        }
    }
} finally { Stop-OwnExcel $x }
Move-Item "$temp\objects.xlsx" $Out -Force
Remove-Item $temp -Recurse -Force -Confirm:$false
python "$PSScriptRoot\scrub.py" $Out
