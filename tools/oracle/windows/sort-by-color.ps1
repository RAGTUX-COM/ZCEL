# Reads Excel's Sort by Color: what the submenu of a filter's list offers
# for columns with fills, font colours and icons, what choosing an item
# does to the rows, and what the cell menu's Sort offers and does (Put
# Selected Cell Color, Font Color and Formatting Icon On Top).
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-by-color.ps1 -Log <file> -Seconds 560 [-ScriptArgs '-Only pattern']
#
# Excel is shown on the private desktop rundesk.ps1 makes. Its list is
# opened by a key message to its own window and read and pressed through UI
# Automation. Nothing uses the clipboard. PowerShell 7 and a desktop Excel.
param([string] $Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace ZcelSortColor -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")]
static extern uint GetWindowThreadProcessId(System.IntPtr window, System.IntPtr none);
[DllImport("kernel32.dll")]
static extern uint GetCurrentThreadId();
[DllImport("user32.dll")]
static extern bool AttachThreadInput(uint from, uint to, bool on);
[DllImport("user32.dll")]
static extern bool GetKeyboardState(byte[] keys);
[DllImport("user32.dll")]
static extern bool SetKeyboardState(byte[] keys);
[StructLayout(LayoutKind.Sequential)] struct Place { public int X, Y; }
[DllImport("user32.dll")]
static extern bool ScreenToClient(System.IntPtr window, ref Place at);
// A click at a place of the screen, told to that window alone.
public static void Click(System.IntPtr window, int x, int y) {
    var at = new Place { X = x, Y = y };
    ScreenToClient(window, ref at);
    var l = (System.IntPtr) ((at.Y << 16) | (at.X & 0xFFFF));
    PostMessage(window, 0x200, System.IntPtr.Zero, l); System.Threading.Thread.Sleep(150);
    PostMessage(window, 0x201, (System.IntPtr) 1, l); System.Threading.Thread.Sleep(80);
    PostMessage(window, 0x202, System.IntPtr.Zero, l);
}
// Alt+Down for that window's own thread alone.
public static void AltDown(System.IntPtr window) {
    uint to = GetWindowThreadProcessId(window, System.IntPtr.Zero), me = GetCurrentThreadId();
    AttachThreadInput(me, to, true);
    try {
        var was = new byte[256]; var with = new byte[256];
        GetKeyboardState(was); was.CopyTo(with, 0); with[0x12] = 0x80; with[0xA4] = 0x80;
        SetKeyboardState(with);
        PostMessage(window, 0x104, (System.IntPtr) 0x28, (System.IntPtr) 0x21500001);
        System.Threading.Thread.Sleep(500);
        SetKeyboardState(was);
    } finally { AttachThreadInput(me, to, false); }
}
'@
$A = [System.Windows.Automation.AutomationElement]
$T = [System.Windows.Automation.TreeScope]
$x = Start-OwnExcel -Seconds 540 -PrivateDesktop
try {
    Show-OwnExcel $x
    $x.WindowState = -4143; $x.Left = 0; $x.Top = 0; $x.Width = 1100; $x.Height = 700
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $desk = [ZcelSortColor.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelSortColor.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    $mine = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int] $OwnExcelPid)
    # Rows 2 to 9 of A, each with its number, and in B what was row by row.
    function New-List {
        $s.AutoFilterMode = $false
        [void] $s.Cells.Clear(); [void] $s.Cells.FormatConditions.Delete()
        $s.Range('A1').Value2 = 'N'; $s.Range('B1').Value2 = 'S'
        foreach ($r in 2..9) { $s.Cells($r, 1).Value2 = $r; $s.Cells($r, 2).Value2 = [string] [char] (95 + $r) }
        foreach ($c in @(3, 255), @(5, 65535), @(6, 255), @(8, 65280)) { $s.Cells($c[0], 1).Interior.Color = $c[1] }
        foreach ($c in @(4, 16711680), @(6, 16711680), @(7, 255)) { $s.Cells($c[0], 1).Font.Color = $c[1] }
        [void] $s.Range('A1:B9').AutoFilter()
    }
    function Add-Icons { $i = $s.Range('A2:A7').FormatConditions.AddIconSetCondition(); $i.IconSet = $wb.IconSets.Item(1) }
    function Show-Rows { (2..9 | ForEach-Object { $s.Cells($_, 2).Text }) -join '' }
    function All-Named([string] $name) {
        $out = @()
        foreach ($w in $A::RootElement.FindAll($T::Children, $mine)) {
            $out += @($w.FindAll($T::Subtree, (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name))))
        }
        $out
    }
    function Open-List([string] $at = 'A1') {
        [void] $s.Range($at).Select(); Start-Sleep -Milliseconds 300
        [ZcelSortColor.Win32]::AltDown($grid); Start-Sleep -Milliseconds 900
    }
    function Press($e) {
        $p = $null
        if ($e.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref] $p)) { $p.Expand() }
        elseif ($e.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref] $p)) { $p.Invoke() }
        else { throw "cannot press $($e.Current.Name)" }
        Start-Sleep -Milliseconds 900
    }
    # What stands in Excel's windows, to tell what a list opened adds.
    function Read-All {
        foreach ($w in $A::RootElement.FindAll($T::Children, $mine)) {
            foreach ($e in $w.FindAll($T::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
                try { if ($e.Current.Name) { "$($e.Current.ControlType.ProgrammaticName -replace 'ControlType.') [$($e.Current.Name)]$(if (-not $e.Current.IsEnabled) { ' off' })$(if ($e.Current.HelpText) { " ($($e.Current.HelpText))" })" } } catch {}
            }
        }
    }
    function Read-Popups { Read-All | Where-Object { $_ -notin $script:before } | ForEach-Object { "  $_" } }
    function Send-Click($e, [int] $px, [int] $py) {
        $walk = [System.Windows.Automation.TreeWalker]::RawViewWalker
        while ($e -and -not $e.Current.NativeWindowHandle) { $e = $walk.GetParent($e) }
        [ZcelSortColor.Win32]::Click([IntPtr] $e.Current.NativeWindowHandle, $px, $py)
        Start-Sleep -Milliseconds 900
    }
    function Close-List { foreach ($n in 1..3) { [void] [ZcelSortColor.Win32]::PostMessage($grid, 0x100, [IntPtr] 0x1B, [IntPtr] 1); Start-Sleep -Milliseconds 200 } }
    function Open-Sub { [void] $s.Range('D20').Select(); $script:before = @(Read-All); Open-List; $e = @(All-Named 'Sort by Color')[0]; if (-not $e) { Read-Popups; throw 'no Sort by Color' }; if (-not $e.Current.IsEnabled) { 'greyed' } else { Press $e } }
    if ('list' -match $Only) {
        '=== list, fills and fonts'; New-List; Open-Sub; Read-Popups; Close-List
        '=== list, icons too'; New-List; Add-Icons; Open-Sub; Read-Popups; Close-List
        '=== list, no colours'; New-List; [void] $s.Range('A2:A9').ClearFormats(); Open-Sub; Read-Popups; Close-List
    }
    # Each item of the submenu chosen: the rows after it.
    if ('pick' -match $Only) {
        # The colours take no press from UI Automation: a click told to
        # the list's own window does it.
        foreach ($icons in $false, $true) {
            foreach ($n in 0..$(if ($icons) { 11 } else { 6 })) {
                if ($icons -and $n -lt 7) { continue }
                New-List; if ($icons) { Add-Icons }
                Open-Sub
                $menu = @(All-Named 'Sort by Color' | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Menu })[0]
                if (-not $menu) { "pick $n`: no submenu"; Close-List; continue }
                $items = @($menu.FindAll($T::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::MenuItem))))
                if ($n -ge $items.Count) { "pick $n`: past the end"; Close-List; break }
                $name = $items[$n].Current.Name; $r = $items[$n].Current.BoundingRectangle
                Send-Click $menu ([int] ($r.X + $r.Width / 2)) ([int] ($r.Y + $r.Height / 2))
                $f = $s.AutoFilter.Sort.SortFields
                "pick $n [$name]: $(Show-Rows), fields $($f.Count) $(if ($f.Count) { "on $($f.Item(1).SortOn) order $($f.Item(1).Order) key $($f.Item(1).Key.Address(0,0))" })"
                Close-List
            }
        }
    }
    # The cell menu's Sort, by the ids of its commands.
    if ('menu' -match $Only) {
        $sort = @($x.CommandBars.Item('Cell').Controls | Where-Object { $_.Caption -replace '&' -eq 'Sort' })[0]
        "=== cell menu: $(($sort.Controls | ForEach-Object { "$($_.Caption)=$($_.Id)" }) -join '; ')"
        foreach ($case in @('A3', 12943), @('A5', 12943), @('A2', 12943), @('A4', 12944), @('A7', 12944), @('A2', 12944), @('A3', 12945), @('A7', 12945), @('A9', 12945)) {
            foreach ($icons in $false, $true) {
                if ($icons -ne ($case[1] -eq 12945)) { continue }
                New-List; if ($icons) { Add-Icons }
                [void] $s.Range($case[0]).Select()
                $c = $x.CommandBars.Item('Cell').FindControl([Type]::Missing, $case[1], [Type]::Missing, [Type]::Missing, $true)
                if (-not $c) { "$($case[0]) $($case[1]): no such command"; continue }
                if (-not $c.Enabled) { "$($case[0]) $($c.Caption): greyed"; continue }
                try { $c.Execute(); Start-Sleep -Milliseconds 300; $f = $s.AutoFilter.Sort.SortFields
                    "$($case[0]) $($c.Caption): $(Show-Rows), selected $($x.Selection.Address(0,0)), fields $($f.Count) $(if ($f.Count) { "on $($f.Item(1).SortOn) order $($f.Item(1).Order) key $($f.Item(1).Key.Address(0,0))" })" } catch { "$($case[0]) $($c.Caption): $($_.Exception.Message)" }
            }
        }
        # Twice: what the second does to the first's order.
        New-List; foreach ($at in 'A3', 'A5') { [void] $s.Range($at).Select(); $x.CommandBars.Item('Cell').FindControl([Type]::Missing, 12943, [Type]::Missing, [Type]::Missing, $true).Execute(); "red on top, then $at's: $(Show-Rows), fields $($s.AutoFilter.Sort.SortFields.Count)" }
        # Where a list has no filter, and what counts as a heading.
        New-List; $s.AutoFilterMode = $false; [void] $s.Range('A3').Select(); $x.CommandBars.Item('Cell').FindControl([Type]::Missing, 12943, [Type]::Missing, [Type]::Missing, $true).Execute(); "no filter, A3: $($s.Range('B1').Text) $(Show-Rows)"
    }
    $wb.Saved = $true
} finally { Stop-OwnExcel $x }
