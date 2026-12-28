# Watches when Excel for Windows asks its Sort Warning ("Microsoft Excel
# found data next to your selection"), and what it then sorts: for each
# case a list is made, cells of it are selected, a command of the Data tab
# is pressed in the ribbon, and what Excel shows is written down, answered
# and the cells read again. crates/zcel/src/state/sort_warning.rs has what
# this read.
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-warning.ps1 -Log <file> -Seconds 1500 [-ScriptArgs '-Only pattern']
#
# Excel is shown on the private desktop rundesk.ps1 makes, and the script
# refuses to run elsewhere. The ribbon is pressed through UI Automation and
# the dialogs are read and pressed through MSAA: no key is sent and no
# pointer moved. Alerts stay off, as everywhere. PowerShell 7 and a desktop
# Excel.
param([string] $Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -IgnoreWarnings -CompilerOptions '-nowarn:CS1701' -ReferencedAssemblies 'Accessibility', 'System.Collections', 'System.Runtime.InteropServices', 'System.Threading.Thread' -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic; using Accessibility;
public static class SortAsk {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr h, uint id, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
    [DllImport("oleacc.dll")] static extern int AccessibleChildren(IAccessible a, int start, int n, [Out] object[] kids, out int got);
    [DllImport("ole32.dll", PreserveSig = false)] static extern void CoMarshalInterThreadInterfaceInStream(ref Guid iid, IntPtr unknown, out IntPtr stream);
    [DllImport("ole32.dll", PreserveSig = false)] static extern void CoGetInterfaceAndReleaseStream(IntPtr stream, ref Guid iid, out IntPtr found);
    // Executes a control of a command bar on a thread of its own, since the
    // call returns only once the dialog it brings up is answered.
    public static void Execute(object control) {
        var iid = new Guid("00020400-0000-0000-C000-000000000046");
        IntPtr held = Marshal.GetIUnknownForObject(control), stream;
        CoMarshalInterThreadInterfaceInStream(ref iid, held, out stream);
        Marshal.Release(held);
        var thread = new System.Threading.Thread(() => {
            try {
                IntPtr found;
                CoGetInterfaceAndReleaseStream(stream, ref iid, out found);
                object there = Marshal.GetUniqueObjectForIUnknown(found);
                there.GetType().InvokeMember("Execute", System.Reflection.BindingFlags.InvokeMethod, null, there, null);
            } catch (Exception e) { Failed = e.ToString(); }
        });
        thread.IsBackground = true;
        thread.SetApartmentState(System.Threading.ApartmentState.MTA);
        thread.Start();
    }
    public static string Failed = "";
    // The dialogs that process shows on this thread's desktop.
    public static List<IntPtr> Dialogs(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) { string c = Kind(h); if (c.StartsWith("bosa_sdm") || c == "#32770" || c.StartsWith("NUIDialog")) found.Add(h); }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static string Kind(IntPtr h) { var s = new StringBuilder(64); GetClassName(h, s, 64); return s.ToString(); }
    public static string Title(IntPtr h) { var s = new StringBuilder(256); GetWindowText(h, s, 256); return s.ToString(); }
    static string S(Func<object> f) { try { object v = f(); return v == null ? "" : v.ToString().Replace("\r", " ").Replace("\n", " ").Replace("\0", ""); } catch { return ""; } }
    public class Part { public IAccessible Of; public object Id; public string Role, Name, State, Value, Key; }
    public static List<Part> Parts(IntPtr h) {
        var list = new List<Part>(); Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71"); object o;
        AccessibleObjectFromWindow(h, 0xFFFFFFFC, ref iid, out o); Walk((IAccessible) o, 0, list); return list;
    }
    static void Add(IAccessible a, object id, List<Part> list) {
        list.Add(new Part { Of = a, Id = id, Role = S(() => a.get_accRole(id)), Name = S(() => a.get_accName(id)), State = S(() => a.get_accState(id)), Value = S(() => a.get_accValue(id)), Key = S(() => a.get_accKeyboardShortcut(id)) });
    }
    static void Walk(IAccessible a, int depth, List<Part> list) {
        int n = 0; try { n = a.accChildCount; } catch { }
        if (n <= 0 || depth > 9) return;
        if (n > 80) n = 80;
        object[] kids = new object[n]; int got;
        AccessibleChildren(a, 0, n, kids, out got);
        for (int i = 0; i < got; i++) {
            if (kids[i] is IAccessible) { var c = (IAccessible) kids[i]; Add(c, 0, list); Walk(c, depth + 1, list); } else Add(a, kids[i], list);
        }
    }
    public static bool Press(IntPtr h, string name) {
        foreach (var p in Parts(h)) if (p.Name == name && (p.Role == "43" || p.Role == "45" || p.Role == "44")) { try { p.Of.accDoDefaultAction(p.Id); } catch { return false; } return true; }
        return false;
    }
}
'@
$A = [System.Windows.Automation.AutomationElement]
$T = [System.Windows.Automation.ControlType]
$Below = [System.Windows.Automation.TreeScope]::Descendants
$x = Start-OwnExcel -Seconds 1450 -PrivateDesktop
try {
    Show-OwnExcel $x
    $x.WindowState = -4143; $x.Left = 0; $x.Top = 0; $x.Width = 1300; $x.Height = 700
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $root = $A::FromHandle([IntPtr] $x.Hwnd)
    function Find-Named($type, [string] $name) {
        $root.FindFirst($Below, (New-Object System.Windows.Automation.AndCondition(
            (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)),
            (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)))))
    }
    function Press-Ribbon([string] $id) {
        if ($id -match '^\d+$') {
            # A command of the menu of cells, which the ribbon has not.
            [SortAsk]::Failed = ''
            [SortAsk]::Execute($x.CommandBars.Item('Cell').FindControl([Type]::Missing, [int] $id, [Type]::Missing, [Type]::Missing, $true))
            return $true
        }
        # A table made shows its own tab, and may a moment later.
        for ($try = 0; $try -lt 8 -and -not $b; $try++) {
            $tab = Find-Named $T::TabItem 'Data'
            if ($tab) {
                $picked = $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
                if (-not $picked.Current.IsSelected) { $picked.Select(); Start-Sleep -Milliseconds 900 }
            }
            $b = $root.FindFirst($Below, (New-Object System.Windows.Automation.PropertyCondition($A::AutomationIdProperty, $id)))
            if (-not $b) { Start-Sleep -Milliseconds 400 }
        }
        if (-not $b) { throw "no $id in the ribbon" }
        if (-not $b.Current.IsEnabled) { return $false }
        $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        $true
    }
    function Wait-Dialog([int] $tries = 12) {
        for ($i = 0; $i -lt $tries; $i++) {
            Start-Sleep -Milliseconds 120
            $d = [SortAsk]::Dialogs($OwnExcelPid)
            if ($d.Count) { Start-Sleep -Milliseconds 150; return $d[0] }
        }
        [IntPtr]::Zero
    }
    function Read-Dialog($d) {
        # Its texts, buttons, boxes and what they hold, without its frame
        # and its scroll bars.
        $frame = 'IME', 'Minimize', 'Maximize', 'Context help', 'Close', 'Open', 'Sort Field', 'Add Level', 'Delete Level', 'Copy Level', 'Move Up', 'Move Down', 'Options...', 'OK', 'Cancel'
        $said = foreach ($p in [SortAsk]::Parts($d)) {
            if ($p.Name -and $p.Role -in '41', '43', '44', '45', '46', '34', '42' -and $p.Name -notin $frame -and $p.Name -notmatch '^(Line|Page|Column|Row) (up|down|left|right)$' -and ($p.Role -ne '46' -or $p.Value)) {
                $p.Name + $(if ($p.Role -in '44', '45' -and ([int] $p.State -band 16)) { ' (on)' }) + $(if ($p.Value) { " = $($p.Value)" }) + $(if ([int] $p.State -band 1) { ' (off)' })
            }
        }
        "$([SortAsk]::Title($d)): " + (($said | Select-Object -Unique) -join ' | ')
    }
    function Show-Cells([string] $of) {
        $r = $s.Range($of)
        (1..$r.Rows.Count | ForEach-Object { $row = $_; (1..$r.Columns.Count | ForEach-Object { $c = $r.Cells($row, $_).Text; if ($c) { $c } else { '.' } }) -join '' }) -join ' '
    }
    $head = 'NSC', 'd1v', 'b2w', 'e3x', 'a4y', 'c5z'
    $bare = 'd1v', 'b2w', 'e3x', 'a4y', 'c5z'
    $gap = 'N.C', 'd.v', 'b.w', 'e.x', 'a.y', 'c.z'
    function Put-List([string[]] $rows) {
        while ($s.ListObjects.Count) { $s.ListObjects.Item(1).Unlist() }
        $s.AutoFilterMode = $false
        [void] $s.Cells.Clear()
        $s.Sort.SortFields.Clear()
        for ($r = 0; $r -lt $rows.Count; $r++) { for ($c = 0; $c -lt $rows[$r].Length; $c++) {
            $v = $rows[$r].Substring($c, 1)
            if ($v -ne '.') { if ($v -match '\d') { $s.Cells($r + 1, $c + 1).Value2 = [int] $v } else { $s.Cells($r + 1, $c + 1).Value2 = $v } }
        } }
    }
    $table = { Put-List $head; $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1) | Out-Null }
    $filter = { Put-List $head; [void] $s.Range('A1:C6').AutoFilter() }
    $hidden = { Put-List $head; [void] $s.Range('A1:C6').AutoFilter(2, '>2') }
    # A heading over five cells: numbers as dates when `d` is before them.
    function Put-Days([string[]] $cells, [string] $format = 'yyyy-mm-dd') {
        Put-List 'N'
        $r = 2
        foreach ($c in $cells) {
            $cell = $s.Cells($r, 1); $r++
            if ($c -match '^d') { $cell.NumberFormat = $format; $cell.Value2 = [double] $c.Substring(1) } elseif ($c -match '^\d') { $cell.Value2 = [double] $c } elseif ($c) { $cell.Value2 = $c }
        }
    }
    $total = { Put-List $head; $t = $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1); $t.ShowTotals = $true }
    $hollow = { Put-List 'NSC', 'd.v', 'b.w', 'e.x', 'a.y', 'c.z'; $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1) | Out-Null }
    $right = { Put-List $head; $s.ListObjects.Add(1, $s.Range('B1:C6'), $null, 1) | Out-Null }
    # What is made, what is selected, and what the case is called.
    $cases = @(
        @('one column under its heading', { Put-List $head }, 'A2:A6'),
        @('one column with its heading', { Put-List $head }, 'A1:A6'),
        @('one column, no headings', { Put-List $bare }, 'A1:A5'),
        @('the middle column', { Put-List $head }, 'B2:B6'),
        @('the last column', { Put-List $head }, 'C2:C6'),
        @('some rows of a column', { Put-List $head }, 'A2:A4'),
        @('some rows further down', { Put-List $head }, 'B4:B5'),
        @('two of three columns', { Put-List $head }, 'A2:B6'),
        @('two of three columns with headings', { Put-List $head }, 'A1:B6'),
        @('two columns, some rows', { Put-List $head }, 'A2:B4'),
        @('the last two columns', { Put-List $head }, 'B2:C6'),
        @('the block', { Put-List $head }, 'A1:C6'),
        @('the block without its headings', { Put-List $head }, 'A2:C6'),
        @('some rows of all columns', { Put-List $head }, 'A2:C4'),
        @('one cell', { Put-List $head }, 'A3'),
        @('one row of the list', { Put-List $head }, 'A3:C3'),
        @('two cells of a row', { Put-List $head }, 'A3:B3'),
        @('a whole column', { Put-List $head }, 'A:A'),
        @('two whole columns', { Put-List $head }, 'A:B'),
        @('all whole columns', { Put-List $head }, 'A:C'),
        @('whole rows', { Put-List $head }, '2:4'),
        @('beside an empty column', { Put-List $gap }, 'A2:A6'),
        @('past the end of the list', { Put-List $head }, 'A2:A9'),
        @('over an empty column', { Put-List $head }, 'A2:D6'),
        @('empty cells beside the list', { Put-List $head }, 'D2:D6'),
        @('the middle of a single column', { Put-List 'N', 'd', 'b', 'e', 'a', 'c' }, 'A3:A5'),
        @('one cell beside, in the rows', { Put-List 'N', 'd', 'b', 'e3', 'a', 'c' }, 'A2:A6'),
        @('one cell beside, over the rows', { Put-List 'N3', 'd', 'b', 'e', 'a', 'c' }, 'A2:A6'),
        @('one cell beside, diagonal over', { Put-List 'N3', 'd', 'b', 'e', 'a', 'c' }, 'A3:A6'),
        @('one cell beside, far under', { Put-List 'N', 'd', 'b', 'e', 'a', 'c3' }, 'A2:A4'),
        @('a colour beside', { Put-List 'N', 'd', 'b', 'e', 'a', 'c'; $s.Range('B2:B6').Interior.Color = 255 }, 'A2:A6'),
        @('a heading alone over an empty column', { Put-List 'NS', 'd', 'b', 'e', 'a', 'c' }, 'A1:A6'),
        @('table, one column', $table, 'A2:A6'),
        @('table, a column with its heading', $table, 'A1:A6'),
        @('table, some rows', $table, 'A2:A4'),
        @('table, two columns', $table, 'A2:B6'),
        @('filter, one column', $filter, 'A2:A6'),
        @('filter, a column with its heading', $filter, 'A1:A6'),
        @('filter, some rows', $filter, 'A2:A4'),
        @('filtered, one column', $hidden, 'A4:A6'),
        @('part of a list of one row', { Put-List 'dba' }, 'A1:B1'),
        @('part of a list of one column', { Put-List 'd', 'b', 'a' }, 'A1:A2'),
        @('part of two rows', { Put-List 'dba', '312' }, 'A1:B1'),
        @('past the end, from under it', { Put-List $head }, 'A2:A9', 'A9'),
        @('two columns, the second active', { Put-List $head }, 'A2:B6', 'B3'),
        @('order of dates', { Put-Days 'd46000', 'd45000', 'd47000', 'd44000', 'd45500' }, 'A2:A6'),
        @('order of text, then dates', { Put-Days 'x', 'd45000', 'd47000', 'd44000', 'd45500' }, 'A2:A6'),
        @('order of a number, then dates', { Put-Days '5', 'd45000', 'd47000', 'd44000', 'd45500' }, 'A2:A6'),
        @('order of a date, then numbers', { Put-Days 'd46000', '3', '4', '1', '2' }, 'A2:A6'),
        @('order of a date, then text', { Put-Days 'd46000', 'c', 'b', 'a', 'd' }, 'A2:A6'),
        @('order of an empty cell, then dates', { Put-Days '', 'd45000', 'd47000', 'd44000', 'd45500' }, 'A2:A6'),
        @('order of three dates and two texts', { Put-Days 'x', 'd45000', 'd47000', 'd44000', 'y' }, 'A2:A6'),
        @('order of two dates and three numbers', { Put-Days '1', 'd45000', 'd47000', '4', '3' }, 'A2:A6'),
        @('order of times', { Put-Days @('d0.5', 'd0.25', 'd0.75', 'd0.1', 'd0.2') 'h:mm' }, 'A2:A6'),
        @('order of a number, then text', { Put-Days '5', 'c', 'b', 'a', 'd' }, 'A2:A6'),
        @('order of text, then numbers', { Put-Days 'x', '3', '4', '1', '2' }, 'A2:A6'),
        @('table, a cell of its totals row', $total, 'A7'),
        @('table, a cell of its headings', $total, 'A1'),
        @('table, an empty column', $hollow, 'B3'),
        @('across a table''s edge, outside active', $right, 'A2:B6'),
        @('across a table''s edge, inside active', $right, 'A2:B6', 'B3'),
        @('over a table and beside it', $right, 'A1:C6'),
        @('a whole column of a table', $right, 'B1:B1048576'),
        @('a column of a table and empty cells under it', $right, 'B2:B9'),
        @('the empty cells under a table and it', $right, 'B9:B2', 'B9'),
        @('beside a table, one column', $right, 'A2:A6'),
        @('beside a table, one cell', $right, 'A3'),
        @('from a table past its end', { & $table; $s.Range('A7').Value2 = '0'; $s.Range('A8').Value2 = '1' }, 'A2:A8'),
        @('filtered, two columns', $hidden, 'A2:B6'),
        @('two areas', { Put-List $head }, 'A2:A6,C2:C6')
    )
    $commands = @(@('A to Z', 'SortAscendingExcel'), @('Z to A', 'SortDescendingExcel'), @('Sort dialog', 'SortDialog'), @('Remove Duplicates', 'RemoveDuplicates'), @('its colour on top', '12943'))
    foreach ($case in $cases) {
        foreach ($command in $commands) {
            if ("$($case[0]), $($command[0])" -notmatch $Only) { continue }
            foreach ($answer in 'Expand the selection', 'Continue with the current selection') {
                & $case[1]
                if ($command[1] -eq '12943') { $s.Range('A4:B4').Interior.Color = 255 }
                [void] $s.Range($case[2]).Select()
                if ($case[3]) { [void] $s.Range($case[3]).Activate() } elseif ($command[1] -eq '12943' -and $x.Intersect($x.Selection, $s.Range('A4:B4'))) { [void] $x.Intersect($x.Selection, $s.Range('A4:B4')).Cells(1).Activate() }
                Start-Sleep -Milliseconds 100
                $line = "$($case[0]) $($case[2]), $($command[0])"
                if (-not (Press-Ribbon $command[1])) { "$($line): disabled"; break }
                $d = Wait-Dialog
                $asked = $false
                $said = @()
                for ($n = 0; $d -ne [IntPtr]::Zero -and $n -lt 4; $n++) {
                    $title = [SortAsk]::Title($d)
                    if ($title -like '*Warning') {
                        $asked = $true
                        $said += "asked, $($answer.Split(' ')[0])"
                        if ($Only) { $said += Read-Dialog $d }
                        [void] [SortAsk]::Press($d, $answer)
                        Start-Sleep -Milliseconds 100
                        foreach ($p in [SortAsk]::Parts($d)) { if ($p.Role -eq '43' -and $p.Name -ne 'Cancel') { [void] [SortAsk]::Press($d, $p.Name); break } }
                    } else {
                        $said += Read-Dialog $d
                        [void] [SortAsk]::PostMessage($d, 0x10, 0, 0)
                    }
                    Start-Sleep -Milliseconds 300
                    $d = Wait-Dialog 8
                }
                if (-not $said) { $said = 'nothing asked' }
                "$($line): $($said -join '; '); cells $(Show-Cells 'A1:C6'), selected $($x.Selection.Address(0, 0))"
                if (-not $asked) { break }
            }
        }
    }
    if ([SortAsk]::Failed) { [SortAsk]::Failed }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
