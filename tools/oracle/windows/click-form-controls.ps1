# Opens form-controls.xlsx in an Excel of the script's own, on screen for
# some twenty seconds, presses its controls one after another, and prints
# what the linked cells (K1 to K14) hold after each press. The presses are
# posted to the sheet's window, so the real pointer stays where it is; the
# bars of lists and the boxes of scroll bars follow only the real one and
# do not answer.
#
#   pwsh tools/oracle/windows/click-form-controls.ps1 [-Book file]
param([string] $Book = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle\form-controls.xlsx")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -Namespace ZcelClick -Name Win32 -MemberDefinition @'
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
[void] [ZcelClick.Win32]::SetThreadDpiAwarenessContext([IntPtr] (-4))
$x = Start-OwnExcel -Seconds 150
try {
    Start-Sleep 3
    $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($Book), 0, $true)
    $s = $wb.Sheets.Item(1)
    $x.Visible = $true
    $x.ActiveWindow.Zoom = 100
    Start-Sleep 2
    $desk = [ZcelClick.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelClick.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    $pane = $x.ActiveWindow.Panes(1)
    function Press($px, $py) {
        $l = [IntPtr] (($py -shl 16) -bor ($px -band 0xffff))
        [void] [ZcelClick.Win32]::PostMessage($grid, 0x200, [IntPtr]::Zero, $l)
        [void] [ZcelClick.Win32]::PostMessage($grid, 0x201, [IntPtr] 1, $l)
        Start-Sleep -Milliseconds 60
        [void] [ZcelClick.Win32]::PostMessage($grid, 0x202, [IntPtr]::Zero, $l)
        Start-Sleep -Milliseconds 500
    }
    function Cells {
        (1..14 | ForEach-Object { $t = $s.Range("K$_").Text; if ($t) { $t } else { '-' } }) -join ' '
    }
    # The first press on a window only makes it the active one.
    Press 60 60
    "before: $(Cells)"
    # A control, and how far across and down it the press is.
    foreach ($c in ('Check on', .1, .5), ('Check on', .8, .5), ('Check mixed', .1, .5), ('Check off', .1, .5),
        ('One a', .1, .5), ('One a', .1, .5), ('Two b', .1, .5), ('Free b', .1, .5),
        ('List single', .3, .1), ('List multi', .3, .1), ('Spin', .5, .2), ('Spin', .5, .8),
        ('Scroll down', .5, .97), ('Scroll across', .03, .5), ('A label', .3, .5), ('A button', .3, .5),
        ('Box one', .9, .8)) {
        $q = $s.Shapes.Item($c[0])
        $p = New-Object ZcelClick.Win32+Place
        $p.x = $pane.PointsToScreenPixelsX([int] ($q.Left + $q.Width * $c[1]))
        $p.y = $pane.PointsToScreenPixelsY([int] ($q.Top + $q.Height * $c[2]))
        [void] [ZcelClick.Win32]::ScreenToClient($grid, [ref] $p)
        Press $p.x $p.y
        "$($c[0]): $(Cells) (active cell $($x.ActiveCell.Address(0, 0)))"
    }
    $x.Visible = $false
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
