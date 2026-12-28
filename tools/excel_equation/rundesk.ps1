# Runs a script in a pwsh on a desktop of its own (not the one on the
# screen), so that nothing the script's Excel shows, dropdowns included,
# can appear on the user's screen or take the focus. Waits for it, and fails
# when the script did, or was stopped. This is the only way a script gets
# such a desktop (tools/oracle/README.md); it says so itself with
# Start-OwnExcel -PrivateDesktop.
#   pwsh rundesk.ps1 -Script x.ps1 -Log x.log [-Seconds 540] [-ScriptArgs '...']
#
# -ScriptArgs is PowerShell, as it would stand after the script's name, and may
# hold arguments only: names, numbers, strings, variables and lists of them. A
# file name with a ; & | ( or # in it stands in quotes ('a;b.xls'); outside them
# such a sign would begin a second command, and a file named there is opened
# with the program of its kind, or with a question which that is, on the
# desktop of whoever is at the machine. Those are refused before anything runs
# (test-rundesk.ps1). No key can be sent there, as that desktop never has the
# input; messages posted to a window and UI Automation work as anywhere.
param([Parameter(Mandatory)][string] $Script, [Parameter(Mandatory)][string] $Log, [int] $Seconds = 540, [string] $ScriptArgs = '')
$ErrorActionPreference = 'Stop'
$Script = (Resolve-Path -LiteralPath $Script).ProviderPath
$Log = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Log)
# What a script throws is in the log too.
$what, $to = $Script, $Log | ForEach-Object { "'" + $_.Replace("'", "''") + "'" }
$tokens = $wrong = $null
$tree = [Management.Automation.Language.Parser]::ParseInput("& $what $ScriptArgs", [ref]$tokens, [ref]$wrong)
$refuse = { param($why) throw "-ScriptArgs may hold arguments only ($why): put a file name with ; & | ( or # in quotes, and commands in a script. Nothing was run." }
if ($wrong) { & $refuse $wrong[0].Message }
# A comment, or the sign after which nothing is parsed, would swallow the log,
# and a separator at the end would part it from the script.
if ($tokens | Where-Object { $_.Kind -in 'Comment', 'Semi', 'NewLine' -or $_.Text -eq '--%' }) { & $refuse 'a ; or # or --% or a new line' }
$allowed = 'ScriptBlockAst', 'NamedBlockAst', 'PipelineAst', 'CommandAst', 'CommandParameterAst', 'StringConstantExpressionAst',
    'ExpandableStringExpressionAst', 'ConstantExpressionAst', 'VariableExpressionAst', 'ArrayLiteralAst'
$other = $tree.FindAll({ param($part) $part.GetType().Name -notin $allowed }, $true) | Select-Object -First 1
if ($other) { & $refuse $other.Extent.Text }
$commands = @($tree.FindAll({ param($part) $part -is [Management.Automation.Language.CommandAst] }, $true))
if ($commands.Count -ne 1 -or @($tree.EndBlock.Statements).Count -ne 1 -or $tree.EndBlock.Statements[0].Background) { & $refuse 'more than one command' }
Add-Type -Namespace Gal -Name Desk -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct STARTUPINFO { public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
  public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags; public short wShowWindow, cbReserved2;
  public System.IntPtr lpReserved2, hStdInput, hStdOutput, hStdError; }
[StructLayout(LayoutKind.Sequential)]
public struct PROCESS_INFORMATION { public System.IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
[DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern System.IntPtr CreateDesktop(string name, System.IntPtr dev, System.IntPtr devmode, int flags, uint access, System.IntPtr sa);
[DllImport("user32.dll")] public static extern bool CloseDesktop(System.IntPtr h);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool CreateProcess(string app, System.Text.StringBuilder cmd, System.IntPtr pa, System.IntPtr ta, bool inherit, uint flags, System.IntPtr env, string cwd, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
[DllImport("kernel32.dll")] public static extern bool CloseHandle(System.IntPtr h);
public static int Start(string cmd, string cwd, string desk, out PROCESS_INFORMATION pi) { var si = new STARTUPINFO(); si.cb = Marshal.SizeOf(typeof(STARTUPINFO)); si.lpDesktop = desk;
  if (!CreateProcess(null, new System.Text.StringBuilder(cmd), System.IntPtr.Zero, System.IntPtr.Zero, false, 0x08000000, System.IntPtr.Zero, cwd, ref si, out pi)) return Marshal.GetLastWin32Error(); return 0; }
'@
$name = 'zcelgal' + $PID
$desk = [Gal.Desk]::CreateDesktop($name, [IntPtr]::Zero, [IntPtr]::Zero, 0, 0x10000000, [IntPtr]::Zero)
if ($desk -eq [IntPtr]::Zero) { throw 'CreateDesktop failed' }
try {
    $pi = New-Object Gal.Desk+PROCESS_INFORMATION
    $pwsh = (Get-Process -Id $PID).Path
    $run = "try { & $what $ScriptArgs *> $to } catch { `$_ | Out-String | Add-Content -LiteralPath $to; exit 1 }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($run))
    $cmd = "`"$pwsh`" -NoProfile -EncodedCommand $encoded"
    # CREATE_NO_WINDOW
    $err = [Gal.Desk]::Start($cmd, (Split-Path $Script), "WinSta0\$name", [ref]$pi)
    if ($err) { throw "CreateProcess failed $err" }
    $p = Get-Process -Id $pi.dwProcessId
    $null = $p.Handle
    $done = $p.WaitForExit($Seconds * 1000)
    if (-not $done) { Stop-Process -Id $p.Id -Force -Confirm:$false }
    [void][Gal.Desk]::CloseHandle($pi.hProcess); [void][Gal.Desk]::CloseHandle($pi.hThread)
    if (-not $done) { throw "the script was stopped after $Seconds seconds: see $Log" }
    if ($p.ExitCode) { throw "the script failed: see $Log" }
    'script exited'
} finally { [void][Gal.Desk]::CloseDesktop($desk) }
