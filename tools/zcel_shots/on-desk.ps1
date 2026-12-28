# The half of shots.ps1 that runs on the private desktop: a zcel for each
# part. Started by it alone. The build of zcel it starts looks for itself at
# where it is and refuses any other desktop (`workbook/shots/desk.rs`).
param([Parameter(Mandatory)][string] $Parts, [Parameter(Mandatory)][string] $Exe, [Parameter(Mandatory)][string] $Out, [int] $Seconds = 90)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Shots -Name Desk -MemberDefinition @'
[DllImport("user32.dll")] public static extern System.IntPtr GetThreadDesktop(uint id);
[DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern bool GetUserObjectInformation(System.IntPtr h, int i, System.Text.StringBuilder s, int n, out int need);
'@
$name = New-Object Text.StringBuilder 256
$need = 0
[void][Shots.Desk]::GetUserObjectInformation([Shots.Desk]::GetThreadDesktop([Shots.Desk]::GetCurrentThreadId()), 2, $name, 512, [ref] $need)
# A zcel built without `shots` would not look.
if ("$name" -notlike 'zcelgal*') { throw "this is the desktop '$name', and not a private one: run shots.ps1" }

$failed = 0
foreach ($part in Get-Content -Raw -LiteralPath $Parts | ConvertFrom-Json) {
    "== $($part.name)"
    $start = New-Object Diagnostics.ProcessStartInfo $Exe
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    $config = Join-Path $part.folder 'config'
    New-Item -ItemType Directory $config | Out-Null
    $set = $start.Environment
    # Nothing of the shell this was called from changes a picture.
    foreach ($key in @($set.Keys | Where-Object { $_ -like 'ZCEL_*' })) { [void]$set.Remove($key) }
    foreach ($pair in $part.env) { $key, $value = $pair -split '=', 2; $set[$key] = $value }
    # After those of the part, which must not name the user's own folders.
    $set['ZCEL_SINGLE_INSTANCE'] = '0'
    $set['ZCEL_REDUCE_MOTION'] = '1'
    $set['ZCEL_CONFIG_DIR'] = $config
    $set['ZCEL_APPEARANCE'] = $part.theme
    $set['ZCEL_SHOTS'] = $part.steps
    $set['ZCEL_SHOTS_OUT'] = $Out
    $set['ZCEL_SHOTS_SECONDS'] = "$Seconds"
    if ($part.book) { $start.ArgumentList.Add($part.book) }
    $zcel = [Diagnostics.Process]::Start($start)
    $said = $zcel.StandardOutput.ReadToEndAsync()
    $wrong = $zcel.StandardError.ReadToEndAsync()
    # zcel ends itself; one that was built without `shots` does not.
    if (-not $zcel.WaitForExit(($Seconds + 10) * 1000)) {
        $zcel.Kill()
        'stopped: is this zcel built with --features shots?'
    }
    $zcel.WaitForExit()
    $said.Result.TrimEnd()
    if ($wrong.Result.Trim()) { $wrong.Result.TrimEnd() }
    if ($zcel.ExitCode) { $failed++; "exit $($zcel.ExitCode)" }
}
if ($failed) { throw "$failed parts failed" }
