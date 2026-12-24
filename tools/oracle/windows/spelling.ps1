# What Excel's Spelling dialog stops at: each line of spelling-cases.txt is
# put in a cell of a new workbook as text, the check is run with
# Range.CheckSpelling, and Ignore Once is pressed at every stop, by its
# accessible action and not by keys, in a process of its own
# (spelling-helper.ps1), since the dialog holds Excel up meanwhile.
#
#     powershell -File tools\oracle\windows\spelling.ps1
#
# writes crates/zcel_core/tests/oracle/spelling.txt: the text, a tab, and
# the words stopped at, between " | ", a word said twice after `twice:`.
# `zcel_core/src/spelling.rs` stops at the same. The proofing options are
# the user's; those the fixture was made with are Excel's own (words in
# capitals, words with numbers and addresses passed over, repeated words
# flagged). Nothing is changed in Excel, its dictionaries or its settings,
# and only the Excel started here is closed.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\spelling.txt")
$ErrorActionPreference = "Stop"
$cases = [IO.File]::ReadAllLines("$PSScriptRoot\spelling-cases.txt") | Where-Object { $_ }
$work = Join-Path ([IO.Path]::GetTempPath()) ("zcel-spelling-" + [Guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
Add-Type -Namespace Zsp -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
# A word no dictionary has, after each case, tells where the next begins.
function Marker([int] $n) { "xq" + (($n + 676).ToString().ToCharArray() | ForEach-Object { [char] (98 + 2 * [int]"$_") }) -replace ' ', '' }
$xl = New-Object -ComObject Excel.Application
$xpid = 0; [void] [Zsp.U]::GetWindowThreadProcessId([IntPtr] $xl.Hwnd, [ref] $xpid)
$proc = Get-Process -Id $xpid
$helper = $null
try {
    $xl.Visible = $true; $xl.DisplayAlerts = $false
    $o = $xl.SpellingOptions
    if (-not ($o.IgnoreCaps -and $o.IgnoreMixedDigits -and $o.IgnoreFileNames)) { throw "the proofing options are not Excel's own" }
    $ws = $xl.Workbooks.Add().ActiveSheet
    $ws.Range("A1:B$($cases.Count)").NumberFormat = "@"
    for ($i = 0; $i -lt $cases.Count; $i++) {
        $ws.Cells.Item($i + 1, 1).Value2 = $cases[$i]
        $ws.Cells.Item($i + 1, 2).Value2 = Marker $i
    }
    $helper = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSScriptRoot\spelling-helper.ps1`"", "-ExcelPid", $xpid, "-Work", "`"$work`""
    [void] $ws.Range("A1:B$($cases.Count)").CheckSpelling()
} finally {
    New-Item -ItemType File "$work\stop" | Out-Null
    if ($helper) { [void] $helper.WaitForExit(5000) }
    $xl.DisplayAlerts = $false
    try { foreach ($wb in @($xl.Workbooks)) { $wb.Close($false) }; $xl.Quit() } catch {}
    [void] [Runtime.InteropServices.Marshal]::ReleaseComObject($xl)
    Start-Sleep 2
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
$lines = @("# Made by tools/oracle/windows/spelling.ps1 with Excel 365 for Windows.")
$at = 0; $stops = @()
foreach ($stop in [IO.File]::ReadAllLines("$work\stops")) {
    if ($stop -eq (Marker $at)) { $lines += "$($cases[$at])`t$($stops -join ' | ')"; $at++; $stops = @() }
    else { $stops += $stop }
}
if ($at -ne $cases.Count) { throw "only $at of $($cases.Count) cases were read; see $work" }
[IO.File]::WriteAllText($Out, ($lines -join "`n") + "`n")
Remove-Item -Recurse -LiteralPath $work
