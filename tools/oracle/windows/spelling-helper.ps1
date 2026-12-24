# The other half of spelling.ps1: reads the Spelling dialog of one Excel
# (by process id) through Microsoft Active Accessibility, writes down the
# word it stops at and presses Ignore Once, until the file `stop` appears.
param([int] $ExcelPid, [string] $Work)
Add-Type -ReferencedAssemblies Accessibility -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using Accessibility;
public static class Spelling {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr h, uint id, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
    static IAccessible Dialog(uint pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            var name = new StringBuilder(64); GetClassName(h, name, 64);
            if (p == pid && IsWindowVisible(h) && name.ToString().StartsWith("bosa_sdm")) found = h;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        if (found == IntPtr.Zero) return null;
        Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71"); object o;
        AccessibleObjectFromWindow(found, 0xFFFFFFFC, ref iid, out o);
        return o as IAccessible;
    }
    // The word stopped at, "twice:" before a repeated one, and what presses Ignore Once.
    public static string Stop(uint pid, out Action ignore) {
        ignore = null; string word = null;
        try {
            IAccessible d = Dialog(pid);
            if (d == null) return null;
            for (int i = 1; i <= d.accChildCount; i++) {
                int id = i; string name = (d.get_accName(id) ?? "").Trim(); int role = (int)d.get_accRole(id);
                if (role == 42 && word == null) word = (name.StartsWith("Repeated") ? "twice:" : "") + d.get_accValue(id);
                if (role == 43 && name == "Ignore Once") ignore = () => d.accDoDefaultAction(id);
            }
        } catch { return null; }
        return ignore == null ? null : word;
    }
}
'@
$last = $null
while (-not (Test-Path -LiteralPath "$Work\stop")) {
    $ignore = $null
    $word = [Spelling]::Stop($ExcelPid, [ref] $ignore)
    # The same word may be the stop before, not yet gone, or the next one.
    for ($n = 0; $word -and $word -eq $last -and $n -lt 15; $n++) {
        Start-Sleep -Milliseconds 100
        $word = [Spelling]::Stop($ExcelPid, [ref] $ignore)
    }
    if (-not $word) { Start-Sleep -Milliseconds 40; continue }
    [IO.File]::AppendAllText("$Work\stops", "$word`n")
    $last = $word
    try { $ignore.Invoke() } catch {}
    Start-Sleep -Milliseconds 40
}
