# Runs a script in a pwsh on a desktop of its own (not the one on the
# screen), so that nothing the script's Excel shows, dropdowns included,
# can appear on the user's screen or take the focus. Waits for it.
#   pwsh rundesk.ps1 -Script x.ps1 -Log x.log [-Seconds 540] [-ScriptArgs '...']
param([Parameter(Mandatory)][string] $Script, [Parameter(Mandatory)][string] $Log, [int] $Seconds = 540, [string] $ScriptArgs = '')
$ErrorActionPreference = 'Stop'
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
    $si = New-Object Gal.Desk+STARTUPINFO
    $si.cb = [Runtime.InteropServices.Marshal]::SizeOf($si)
    $si.lpDesktop = "WinSta0\$name"
    $pi = New-Object Gal.Desk+PROCESS_INFORMATION
    $pwsh = (Get-Process -Id $PID).Path
    $cmd = "`"$pwsh`" -NoProfile -Command `"& '$Script' $ScriptArgs *> '$Log'`""
    # CREATE_NO_WINDOW
    $err = [Gal.Desk]::Start($cmd, (Split-Path $Script), "WinSta0\$name", [ref]$pi)
    if ($err) { throw "CreateProcess failed $err" }
    $p = Get-Process -Id $pi.dwProcessId
    if (-not $p.WaitForExit($Seconds * 1000)) { "timeout: stopping the script's pwsh $($p.Id)"; Stop-Process -Id $p.Id -Force -Confirm:$false }
    else { "script exited" }
    [void][Gal.Desk]::CloseHandle($pi.hProcess); [void][Gal.Desk]::CloseHandle($pi.hThread)
} finally { [void][Gal.Desk]::CloseDesktop($desk) }
