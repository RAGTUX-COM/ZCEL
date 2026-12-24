# Presses Space, Delete and the box of checkbox cells in an Excel of the
# script's own, on screen for some forty seconds, and prints what the
# cells hold after each: "input/box", where the box is 2 for a checkbox
# cell and 0 for a plain one. The keys and clicks are posted to the
# sheet's window, so the real keyboard and pointer are left alone. zcel's
# rules (crates/zcel/src/state/checkboxes.rs) are what this showed.
#
#   pwsh tools/oracle/windows/checkbox-keys.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -Namespace ZcelKeys -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")]
public static extern System.IntPtr SetThreadDpiAwarenessContext(System.IntPtr context);
[DllImport("user32.dll")]
public static extern bool ScreenToClient(System.IntPtr window, ref Place p);
public struct Place { public int x; public int y; }
'@
# Excel's own pixels, not those of a scaled view of the screen.
[void] [ZcelKeys.Win32]::SetThreadDpiAwarenessContext([IntPtr] (-4))
$space, $delete = 0x20, 0x2E
$x = Start-OwnExcel -Seconds 160
try {
    Start-Sleep 3
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $x.Visible = $true
    $x.ActiveWindow.Zoom = 100
    Start-Sleep 2
    $desk = [ZcelKeys.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelKeys.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    $pane = $x.ActiveWindow.Panes(1)
    function Post($message, $w, $l) {
        [void] [ZcelKeys.Win32]::PostMessage($grid, $message, [IntPtr] $w, [IntPtr] $l)
    }
    function Key($key) {
        Post 0x100 $key 1
        Post 0x101 $key 0xC0000001L
        Start-Sleep -Milliseconds 600
        # A key that began an entry leaves Excel busy: Escape ends it.
        foreach ($try in 1..6) {
            try { $null = $s.Range('A1').Formula; return } catch {
                'began an entry'
                Post 0x100 0x1B 1
                Post 0x101 0x1B 0xC0000001L
                Start-Sleep -Milliseconds 700
            }
        }
    }
    function Click($cell, $across) {
        $r = $s.Range($cell)
        $p = New-Object ZcelKeys.Win32+Place
        $p.x = $pane.PointsToScreenPixelsX([int] ($r.Left + $r.Width * $across))
        $p.y = $pane.PointsToScreenPixelsY([int] ($r.Top + $r.Height / 2))
        [void] [ZcelKeys.Win32]::ScreenToClient($grid, [ref] $p)
        $l = ($p.y -shl 16) -bor ($p.x -band 0xffff)
        Post 0x200 0 $l
        Post 0x201 1 $l
        Start-Sleep -Milliseconds 60
        Post 0x202 0 $l
        Start-Sleep -Milliseconds 600
    }
    function Show($what, $range) {
        $cells = foreach ($c in $s.Range($range).Cells) { "[$($c.Formula)]/$($c.CellControl.Type)" }
        "${what}: $($cells -join ' ')"
    }
    function Fill($row) {
        $s.Range("A$row").Value2 = $true
        $s.Range("B$row").Value2 = $false
        $s.Range("D$row").Formula = '=1=1'
        $s.Range("E$row").Value2 = 'word'
        $s.Range("A${row}:E$row").CellControl.SetCheckbox()
        [void] $s.Range("C$row").ClearContents()
        $s.Range("F$row").Value2 = 7
        # Excel takes the new boxes into account a moment later.
        Start-Sleep 2
    }
    # The first clicks bring the window to life, and the first Space of a
    # session begins an entry whatever the cell is.
    Click 'A9' .5
    Click 'B9' .5
    Fill 1
    [void] $s.Range('A1').Select()
    'first Space:'
    Key $space
    Show 'made' 'A1:F1'
    [void] $s.Range('A1:F1').Select()
    Start-Sleep 1
    Key $space; Show 'Space with TRUE active' 'A1:F1'
    Key $space; Show 'Space with FALSE active' 'A1:F1'
    [void] $s.Range('D1').Select()
    Key $space; Show 'Space on a formula' 'D1'
    [void] $s.Range('E1').Select()
    Key $space; Show 'Space on text' 'E1'
    Fill 3
    [void] $s.Range('A3:F3').Select()
    foreach ($time in 1..3) { Key $delete; Show "Delete, time $time" 'A3:F3' }
    Fill 5
    Click 'B5' .5; Show 'a click on a box' 'B5'
    Click 'C5' .5; Show 'a click on an empty box' 'C5'
    Click 'B5' .1; Show 'a click beside a box' 'B5'
    "active: $($x.ActiveCell.Address(0, 0))"
    [void] $s.Range('A5:F5').ClearContents()
    Show 'Clear Contents' 'A5:F5'
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
