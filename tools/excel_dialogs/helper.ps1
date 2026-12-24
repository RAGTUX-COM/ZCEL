# Watches one Excel (by process id) for dialogs; writes down each one's
# controls as MSAA gives them (role, name, access key, state, value,
# place), then closes it with WM_CLOSE. Stops when the stop file appears.
param([int] $ExcelPid, [string] $Log, [string] $Stop)
$ErrorActionPreference = 'Continue'
function Say($s) { Add-Content -LiteralPath $Log -Value $s -Encoding utf8 }
Add-Type -ReferencedAssemblies 'Accessibility' -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic; using Accessibility;
public static class Dlg {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr h, uint id, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
    [DllImport("oleacc.dll")] static extern int AccessibleChildren(IAccessible a, int start, int n, [Out] object[] kids, out int got);
    public static List<IntPtr> Dialogs(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) { var s = new StringBuilder(64); GetClassName(h, s, 64); string c = s.ToString(); if (c.StartsWith("bosa_sdm") || c == "#32770" || c.StartsWith("NUIDialog")) found.Add(h); }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static string Title(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); var c = new StringBuilder(64); GetClassName(h, c, 64); RECT r; GetWindowRect(h, out r); return c + "\t" + s + "\t" + (r.R - r.L) + "x" + (r.B - r.T); }
    static IAccessible Client(IntPtr h) {
        Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71"); object o;
        AccessibleObjectFromWindow(h, 0xFFFFFFFC, ref iid, out o);
        return (IAccessible)o;
    }
    static string S(Func<object> f) { try { object v = f(); return v == null ? "" : v.ToString().Replace("\t", " ").Replace("\r", " ").Replace("\n", " ").Replace("\0", ""); } catch { return ""; } }
    public static List<string> Items(IntPtr h) { var list = new List<string>(); RECT r; GetWindowRect(h, out r); Walk(Client(h), 0, list, r); return list; }
    static void Line(IAccessible a, object id, int depth, List<string> list, RECT r) {
        int x=0,y=0,w=0,hh=0; try { a.accLocation(out x, out y, out w, out hh, id); } catch {}
        list.Add(depth + "\t" + S(() => a.get_accRole(id)) + "\t" + S(() => a.get_accName(id)) + "\t" + S(() => a.get_accKeyboardShortcut(id)) + "\t" + S(() => a.get_accState(id)) + "\t" + S(() => a.get_accValue(id)) + "\t" + (x - r.L) + "," + (y - r.T) + "," + w + "," + hh);
    }
    static void Walk(IAccessible a, int depth, List<string> list, RECT r) {
        int n = 0; try { n = a.accChildCount; } catch { }
        if (n <= 0 || depth > 9) return;
        if (n > 60) n = 60;
        object[] kids = new object[n]; int got;
        AccessibleChildren(a, 0, n, kids, out got);
        for (int i = 0; i < got; i++) {
            object k = kids[i];
            if (k is IAccessible) { IAccessible c = (IAccessible)k; Line(c, 0, depth, list, r); string role = S(() => c.get_accRole(0)); if (role != "33" && role != "46") Walk(c, depth + 1, list, r); }
            else Line(a, k, depth, list, r);
        }
    }
}
'@
$seen = @{}
while (-not (Test-Path -LiteralPath $Stop)) {
    $ds = [Dlg]::Dialogs($ExcelPid)
    if ($ds.Count -gt 0) {
        $d = $ds[0]
        if (-not $seen.ContainsKey($d)) {
            Start-Sleep -Milliseconds 700
            Say "dialog`t$([Dlg]::Title($d))"
            try { foreach ($l in [Dlg]::Items($d)) { Say "  $l" } } catch { Say "failed`t$_" }
            $seen[$d] = 1
        }
        [void] [Dlg]::PostMessage($d, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 500
    } else { Start-Sleep -Milliseconds 150 }
}
