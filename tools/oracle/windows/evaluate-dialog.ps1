# Drives Excel's Evaluate Formula dialogs for make-evaluate.ps1 and writes
# down what each shows. Runs under Windows PowerShell 5.1, whose .NET has
# the Accessibility assembly; make-evaluate.ps1 starts it.
#
# The dialog has no object model. It is read through MSAA (the text of
# its Reference and Evaluation boxes, and which buttons can be pressed)
# and its buttons are pressed by their default action; nothing is typed
# and no window is brought forward. Only dialogs of the Excel process
# given are touched, and each is closed by a WM_CLOSE to its own handle.
#
# -Plan is a file with one line per dialog to come, each a string of
# actions: E Evaluate, I Step In, O Step Out, A Evaluate until the
# button reads Restart. After the dialog opens and after each action a
# line goes to -Log:
#
#     state <tab> reference <tab> evaluation <tab> buttons
#
# where buttons holds E, I and O for those that can be pressed, and R
# when Evaluate has become Restart. `dialog n` precedes each dialog.
param([int] $ExcelPid, [string] $Plan, [string] $Log)
$ErrorActionPreference = 'Continue'
function Say($s) { Add-Content -LiteralPath $Log -Value $s -Encoding utf8 }
Add-Type -ReferencedAssemblies 'Accessibility' -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic; using Accessibility;
public static class Sdm {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr h, uint id, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
    [DllImport("oleacc.dll")] static extern int AccessibleChildren(IAccessible a, int start, int n, [Out] object[] kids, out int got);
    public static IntPtr Dialog(uint pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid) { var s = new StringBuilder(64); GetClassName(h, s, 64); if (s.ToString().StartsWith("bosa_sdm")) { found = h; return false; } }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    static IAccessible Client(IntPtr h) {
        Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71"); object o;
        AccessibleObjectFromWindow(h, 0xFFFFFFFC, ref iid, out o);
        return (IAccessible)o;
    }
    // role, name, value, state and default action of each thing in the dialog
    public static List<string[]> Items(IntPtr h) {
        var list = new List<string[]>();
        Walk(Client(h), 0, list);
        return list;
    }
    static string S(Func<object> f) { try { object v = f(); return v == null ? "" : v.ToString(); } catch { return "!"; } }
    static void Walk(IAccessible a, int depth, List<string[]> list) {
        int n = 0; try { n = a.accChildCount; } catch { }
        if (n <= 0 || depth > 6) return;
        object[] kids = new object[n]; int got;
        AccessibleChildren(a, 0, n, kids, out got);
        for (int i = 0; i < got; i++) {
            object k = kids[i];
            if (k is IAccessible) {
                IAccessible c = (IAccessible)k;
                list.Add(new[] { depth.ToString(), S(() => c.get_accRole(0)), S(() => c.get_accName(0)), S(() => c.get_accValue(0)), S(() => c.get_accState(0)), S(() => c.get_accDefaultAction(0)) });
                Walk(c, depth + 1, list);
            } else {
                list.Add(new[] { depth.ToString(), S(() => a.get_accRole(k)), S(() => a.get_accName(k)), S(() => a.get_accValue(k)), S(() => a.get_accState(k)), S(() => a.get_accDefaultAction(k)) });
            }
        }
    }
    public static bool Press(IntPtr h, string name) { return Find(Client(h), name, 0); }
    static bool Find(IAccessible a, string name, int depth) {
        int n = 0; try { n = a.accChildCount; } catch { }
        if (n <= 0 || depth > 6) return false;
        object[] kids = new object[n]; int got;
        AccessibleChildren(a, 0, n, kids, out got);
        for (int i = 0; i < got; i++) {
            object k = kids[i];
            if (k is IAccessible) {
                IAccessible c = (IAccessible)k;
                if (S(() => c.get_accName(0)) == name && S(() => c.get_accRole(0)) == "43") { c.accDoDefaultAction(0); return true; }
                if (Find(c, name, depth + 1)) return true;
            } else if (S(() => a.get_accName(k)) == name && S(() => a.get_accRole(k)) == "43") { a.accDoDefaultAction(k); return true; }
        }
        return false;
    }
}
'@

function State($dialog) {
    $reference = ''; $evaluation = ''; $buttons = ''
    foreach ($item in [Sdm]::Items($dialog)) {
        if ($item[1] -eq '20' -and $item[2] -eq 'Reference:') { $reference = $item[3] }
        if ($item[1] -eq '20' -and $item[2] -eq 'Evaluation:') { $evaluation = $item[3] }
        if ($item[1] -eq '43' -and $item[4] -eq '0') {
            switch ($item[2]) { 'Evaluate' { $buttons += 'E' } 'Restart' { $buttons += 'R' } 'Step In' { $buttons += 'I' } 'Step Out' { $buttons += 'O' } }
        }
    }
    Say "state`t$reference`t$evaluation`t$buttons"
    $buttons
}

$plans = @(Get-Content -LiteralPath $Plan)
$last = [IntPtr]::Zero
for ($n = 0; $n -lt $plans.Count; $n++) {
    $dialog = [IntPtr]::Zero
    for ($i = 0; $i -lt 300; $i++) {
        $dialog = [Sdm]::Dialog($ExcelPid)
        if ($dialog -ne [IntPtr]::Zero -and $dialog -ne $last) { break }
        $dialog = [IntPtr]::Zero
        Start-Sleep -Milliseconds 100
    }
    if ($dialog -eq [IntPtr]::Zero) { Say "no dialog $n"; exit 1 }
    Start-Sleep -Milliseconds 200
    Say "dialog`t$n"
    try {
        $buttons = State $dialog
        foreach ($ch in $plans[$n].ToCharArray()) {
            $times = 1; $name = @{ 'E' = 'Evaluate'; 'I' = 'Step In'; 'O' = 'Step Out'; 'A' = 'Evaluate' }[[string] $ch]
            if ($ch -eq 'A') { $times = 60 }
            for ($k = 0; $k -lt $times; $k++) {
                if ($ch -eq 'A' -and $buttons -notmatch 'E') { break }
                if (-not [Sdm]::Press($dialog, $name)) { Say "cannot $name"; break }
                Start-Sleep -Milliseconds 120
                $buttons = State $dialog
            }
        }
    } catch { Say "failed`t$_" }
    finally { [void] [Sdm]::PostMessage($dialog, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
    $last = $dialog
    for ($i = 0; $i -lt 100 -and [Sdm]::Dialog($ExcelPid) -eq $dialog; $i++) { Start-Sleep -Milliseconds 50 }
    $last = [IntPtr]::Zero
}
