# Says what Excel for Windows does with the objects of a protected sheet
# that are Locked and those that are not, and whose text is: which a press
# selects, what typing on them does, and which form controls still change
# their linked cell, locked or not. zcel does the same
# (crates/zcel/src/state/protection.rs, crates/zcel_core/src/book/drawings.rs).
#
#   pwsh tools/oracle/windows/protected-objects.ps1
#
# The presses are posted to the sheet's window, so the real pointer stays
# where it is, and Excel is shown on a desktop of its own, which is on no
# screen (own-desktop.ps1). A line reads what was pressed, what is selected
# after it, and what the linked cells hold. With its alerts off Excel shows
# no refusal: a cell or a text that stays as it was tells of one.
# PowerShell 7 and a desktop Excel.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\own-desktop.ps1"
if (-not (Test-OwnDesktop)) { Invoke-OnOwnDesktop $PSCommandPath; return }
Add-Type -AssemblyName Microsoft.VisualBasic
Add-Type -Namespace ZcelProtected -Name Win32 -MemberDefinition @'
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
[void] [ZcelProtected.Win32]::SetThreadDpiAwarenessContext([IntPtr] (-4))

$x = Start-OwnExcel -Seconds 500
try {
    Show-OnOwnDesktop $x
    $x.WindowState = -4143
    $x.Width = 1000; $x.Height = 600
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $x.ActiveWindow.Zoom = 100
    $s.Range('K2').Locked = $false
    $s.Range('K4').Locked = $false
    $names = [Collections.Generic.List[string]]::new()
    function Add-Object([string] $name, $shape, [bool] $locked, $text) {
        $shape.Name = $name
        $shape.Locked = $locked
        if ($null -ne $text) { $shape.OLEFormat.Object.LockedText = $text }
        $names.Add($name)
    }
    Add-Object 'shape, locked' ($s.Shapes.AddShape(1, 20, 40, 60, 24)) $true $true
    Add-Object 'shape, free' ($s.Shapes.AddShape(1, 100, 40, 60, 24)) $false $true
    Add-Object 'shape, locked, text free' ($s.Shapes.AddShape(1, 180, 40, 60, 24)) $true $false
    Add-Object 'shape, free, text free' ($s.Shapes.AddShape(1, 260, 40, 60, 24)) $false $false
    foreach ($name in $names) { $s.Shapes.Item($name).TextFrame2.TextRange.Text = 'T' }
    Add-Object 'chart, locked' ($s.Shapes.AddChart2(201, 51, 20, 80, 100, 60)) $true $null
    Add-Object 'chart, free' ($s.Shapes.AddChart2(201, 51, 140, 80, 100, 60)) $false $null
    $n = 0
    foreach ($box in ('check box, locked, cell locked', $true, '$K$1'), ('check box, locked, cell free', $true, '$K$2'),
        ('check box, free, cell locked', $false, '$K$3'), ('check box, free, cell free', $false, '$K$4'),
        ('check box, locked, no cell', $true, ''), ('check box, free, no cell', $false, '')) {
        $made = $s.Shapes.AddFormControl(1, 20 + 90 * ($n % 4), 160 + 25 * [math]::Floor($n / 4), 80, 18)
        if ($box[2]) { $made.ControlFormat.LinkedCell = $box[2] }
        Add-Object $box[0] $made $box[1] $true
        $n++
    }
    $spin = $s.Shapes.AddFormControl(9, 300, 185, 18, 36)
    $spin.ControlFormat.LinkedCell = '$K$5'
    Add-Object 'spin button, locked, cell locked' $spin $true $null

    $desk = [ZcelProtected.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelProtected.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    function Send($window, [uint32] $message, $w, $l) { [void] [ZcelProtected.Win32]::PostMessage($window, $message, [IntPtr] $w, [IntPtr] $l) }
    function Press([int] $px, [int] $py) {
        $at = ($py -shl 16) -bor ($px -band 0xffff)
        Send $grid 0x200 0 $at
        Send $grid 0x201 1 $at
        Start-Sleep -Milliseconds 60
        Send $grid 0x202 0 $at
        Start-Sleep -Milliseconds 700
    }
    function Press-Object($shape) {
        $pane = $x.ActiveWindow.Panes(1)
        $p = New-Object ZcelProtected.Win32+Place
        $p.x = $pane.PointsToScreenPixelsX([int] ($shape.Left + $shape.Width * .3))
        $p.y = $pane.PointsToScreenPixelsY([int] ($shape.Top + $shape.Height * .5))
        [void] [ZcelProtected.Win32]::ScreenToClient($grid, [ref] $p)
        Press $p.x $p.y
    }
    function Press-Escape {
        Send $grid 0x100 0x1B 1
        Start-Sleep -Milliseconds 60
        Send $grid 0x101 0x1B 0xC0000001L
        Start-Sleep -Milliseconds 400
    }
    function Get-Selected {
        try {
            $now = $x.Selection
            $kind = [Microsoft.VisualBasic.Information]::TypeName($now)
            if ($x.ActiveChart) { "chart '$($x.ActiveChart.Parent.Name)'" }
            elseif ($kind -eq 'Range') { "cell $($now.Address(0, 0))" } else { "$kind '$($now.Name)'" }
        } catch { 'busy' }
    }
    function Get-Cells {
        try { (1..5 | ForEach-Object { $t = $s.Range("K$_").Text; if ($t) { $t } else { '-' } }) -join ' ' } catch { 'busy' }
    }
    $s.Protect('', $true, $true, $true)
    # The first press on a window only makes it the active one.
    Press 60 40
    "K1 to K5: $(Get-Cells)"
    foreach ($name in $names) {
        $shape = $s.Shapes.Item($name)
        Press-Object $shape
        "$($name): $(Get-Selected), K1 to K5: $(Get-Cells)"
        if ($name -like 'shape*') {
            # A letter typed on it.
            Send $grid 0x102 0x71 1
            Start-Sleep -Milliseconds 700
                Press-Escape
            $text = try { $shape.TextFrame2.TextRange.Text } catch { 'not told' }
            "    q typed: text '$text'"
        }
        Press-Escape
        Press-Escape
        [void] $s.Range('A1').Select()
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
