# Runs a script on a Windows desktop of its own, which is on no screen: what
# its Excel shows there, dialogs and lists included, nobody sees, and it
# takes the focus from nobody. Dot-source it after own-excel.ps1, then:
#
#     if (-not (Test-OwnDesktop)) { Invoke-OnOwnDesktop $PSCommandPath; return }
#     $x = Start-OwnExcel -Seconds 300
#     try { Show-OnOwnDesktop $x; ... } finally { Stop-OwnExcel $x }
#
# No key can be sent there, as that desktop never has the input; messages
# posted to a window and UI Automation work as anywhere.

if (-not ('ZcelOracle.Desktop' -as [type])) {
    Add-Type -Namespace ZcelOracle -Name Desktop -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct Startup {
    public int size; public string reserved; public string desktop; public string title;
    public int x, y, width, height, columns, rows, fill, flags; public short show, reserved2;
    public System.IntPtr reserved3, input, output, error;
}
[StructLayout(LayoutKind.Sequential)]
public struct Started { public System.IntPtr process, thread; public int processId, threadId; }
[DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern System.IntPtr CreateDesktop(string name, System.IntPtr device, System.IntPtr mode, int flags, uint access, System.IntPtr security);
[DllImport("user32.dll")]
public static extern bool CloseDesktop(System.IntPtr desktop);
[DllImport("user32.dll")]
static extern System.IntPtr GetThreadDesktop(uint thread);
[DllImport("kernel32.dll")]
static extern uint GetCurrentThreadId();
[DllImport("user32.dll")]
static extern uint GetWindowThreadProcessId(System.IntPtr window, out uint process);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
static extern bool GetUserObjectInformation(System.IntPtr what, int which, System.Text.StringBuilder text, int size, out int needed);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
static extern bool CreateProcess(string program, System.Text.StringBuilder command, System.IntPtr a, System.IntPtr b, bool inherit, uint flags, System.IntPtr environment, string folder, ref Startup how, out Started started);
[DllImport("kernel32.dll")]
public static extern bool CloseHandle(System.IntPtr handle);
static string NameOf(uint thread) {
    var text = new System.Text.StringBuilder(256); int needed;
    GetUserObjectInformation(GetThreadDesktop(thread), 2, text, 512, out needed);
    return text.ToString();
}
/// The name of the desktop this thread is on, or that a window is on.
public static string Here() { return NameOf(GetCurrentThreadId()); }
public static string Of(System.IntPtr window) { uint process; return NameOf(GetWindowThreadProcessId(window, out process)); }
/// Starts a program there without a console window; 0, or why it did not.
public static int Start(string command, string desktop, out Started started) {
    var how = new Startup(); how.size = Marshal.SizeOf(typeof(Startup)); how.desktop = "WinSta0\\" + desktop;
    var line = new System.Text.StringBuilder(command);
    return CreateProcess(null, line, System.IntPtr.Zero, System.IntPtr.Zero, false, 0x08000000, System.IntPtr.Zero, null, ref how, out started) ? 0 : Marshal.GetLastWin32Error();
}
'@
}

# Whether this script runs on such a desktop already.
function Test-OwnDesktop { [ZcelOracle.Desktop]::Here() -like 'zcel-oracle-*' }

# Runs the script `$Script` on one and gives what it writes. It is stopped
# after so many seconds, which should be more than its Excel's watchdog has.
function Invoke-OnOwnDesktop([string] $Script, [int] $Seconds = 600) {
    $name = "zcel-oracle-$PID"
    $said = [IO.Path]::GetTempFileName()
    $desktop = [ZcelOracle.Desktop]::CreateDesktop($name, [IntPtr]::Zero, [IntPtr]::Zero, 0, 0x10000000, [IntPtr]::Zero)
    if ($desktop -eq [IntPtr]::Zero) { throw 'no desktop could be made' }
    try {
        $quoted = { param($path) "'" + $path.Replace("'", "''") + "'" }
        $run = "try { & $(& $quoted $Script) *> $(& $quoted $said) } catch { `$_ | Out-String | Add-Content $(& $quoted $said); exit 1 }"
        $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($run))
        $started = New-Object ZcelOracle.Desktop+Started
        $pwsh = (Get-Process -Id $PID).Path
        $failed = [ZcelOracle.Desktop]::Start("`"$pwsh`" -NoProfile -EncodedCommand $encoded", $name, [ref] $started)
        if ($failed) { throw "the script could not be started: error $failed" }
        $process = Get-Process -Id $started.processId
        $null = $process.Handle
        $done = $process.WaitForExit($Seconds * 1000)
        if (-not $done) { Stop-Process -Id $process.Id -Force -Confirm:$false }
        [void] [ZcelOracle.Desktop]::CloseHandle($started.process)
        [void] [ZcelOracle.Desktop]::CloseHandle($started.thread)
        Get-Content $said
        if (-not $done) { throw "the script was stopped after $Seconds seconds" }
        if ($process.ExitCode) { throw 'the script failed: see above' }
    } finally {
        [void] [ZcelOracle.Desktop]::CloseDesktop($desktop)
        Remove-Item $said -Confirm:$false
    }
}

# Shows the Excel started here, if it is on such a desktop and no other.
# Stop-OwnExcel puts its window back where it was, as after Show-OwnExcel.
function Show-OnOwnDesktop($x) {
    $on = [ZcelOracle.Desktop]::Of([IntPtr] $x.Hwnd)
    if ($on -notlike 'zcel-oracle-*') { throw "Excel is on the desktop '$on', where it would be seen" }
    if (-not $script:OwnExcelPlace) {
        $script:OwnExcelPlace = @{ State = $x.WindowState; Left = $x.Left; Top = $x.Top; Width = $x.Width; Height = $x.Height }
    }
    $x.Visible = $true
}
