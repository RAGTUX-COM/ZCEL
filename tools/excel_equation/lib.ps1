# Shared helpers: an Excel of our own, shown off the left edge of the
# screen, and UI Automation helpers. Sends no keys.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Windows.Forms
. (Join-Path $PSScriptRoot '..\oracle\windows\own-excel.ps1')
# Where what is read is written: a folder outside the repository.
$Out = $env:ZCEL_EQUATION_OUT
if (-not $Out -or -not (Test-Path $Out)) { throw 'set ZCEL_EQUATION_OUT to a scratch folder' }
if (-not ('Gal.W' -as [type])) {
    Add-Type -Namespace Gal -Name W -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint processId);
[DllImport("user32.dll")] public static extern System.IntPtr GetThreadDesktop(uint tid);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool GetUserObjectInformation(System.IntPtr h, int idx, System.Text.StringBuilder sb, int len, out int needed);
public static string DeskOfWindow(System.IntPtr hwnd) { uint p; uint tid = GetWindowThreadProcessId(hwnd, out p); var sb = new System.Text.StringBuilder(256); int n; GetUserObjectInformation(GetThreadDesktop(tid), 2, sb, 512, out n); return sb.ToString(); }
'@
}
$A = [System.Windows.Automation.AutomationElement]
$TW = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$RW = [System.Windows.Automation.TreeWalker]::RawViewWalker
$Scope = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$script:Galdir = $Out

function Kids($e, $walker = $TW) { $l = @(); $c = $walker.GetFirstChild($e); while ($null -ne $c) { $l += $c; $c = $walker.GetNextSibling($c) }; , $l }
function ByName($root, $name) {
    $cond = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)
    $root.FindFirst($Scope::Descendants, $cond)
}
function Get-Patterns($e) {
    $p = @()
    foreach ($pat in $e.GetSupportedPatterns()) { $p += $pat.ProgrammaticName -replace 'PatternIdentifiers.Pattern', '' }
    ($p -join ',')
}
function Get-State($e) {
    $s = ''
    try { $x = $e.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern); $s += 'expand=' + $x.Current.ExpandCollapseState + ';' } catch {}
    try { $v = $e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern); $s += 'value=' + $v.Current.Value + ';' } catch {}
    try { $v = $e.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern); $s += 'sel=' + $v.Current.IsSelected + ';' } catch {}
    $s
}
function ConvertTo-SafeInt($v) { if ([double]::IsInfinity($v) -or [double]::IsNaN($v)) { -1 } else { [int]$v } }
function Dump($e, $depth, $w, $max = 14) {
    $c = $e.Current
    $r = $c.BoundingRectangle
    $w.WriteLine(('  ' * $depth) + ("[{0}] '{1}' id='{10}' cls={2} en={3} off={4} x={5} y={6} w={7} h={8} pat={9} st={11} help='{12}' desc='{13}'" -f `
            $c.ControlType.ProgrammaticName.Replace('ControlType.', ''), $c.Name, $c.ClassName, $c.IsEnabled, $c.IsOffscreen, (ConvertTo-SafeInt $r.X), (ConvertTo-SafeInt $r.Y), (ConvertTo-SafeInt $r.Width), (ConvertTo-SafeInt $r.Height), (Get-Patterns $e), $c.AutomationId, (Get-State $e), $c.HelpText, $c.ItemStatus))
    if ($depth -ge $max) { return }
    foreach ($k in (Kids $e)) { Dump $k ($depth + 1) $w $max }
}

# Starts our Excel hidden, moves it off the left edge, shows it, and checks
# that its window is wholly left of every screen; hides it and throws if not.
function Start-OffscreenExcel([int] $Seconds = 540, [string] $Tag = '') {
    $x = Start-OwnExcel -Seconds $Seconds
    $script:XlPid = $script:OwnExcelPid
    [IO.File]::WriteAllText((Join-Path $script:Galdir "pid$Tag.txt"), "excel pid=$($script:XlPid) started=$($script:OwnExcelStarted)`n")
    # Only ever shown on a desktop of our own (see rundesk.ps1), never the user's.
    $script:Desk = [Gal.W]::DeskOfWindow([IntPtr]$x.Hwnd)
    if ($script:Desk -notlike 'zcelgal*') { Stop-OwnExcel $x; throw "Excel is on desktop '$($script:Desk)', not ours" }
    $x.WindowState = -4143
    $x.Left = -4000; $x.Top = 0; $x.Width = 1500; $x.Height = 600
    $x.Visible = $true
    Assert-Offscreen $x
    $x
}
function Assert-Offscreen($x) {
    $r = New-Object Gal.W+RECT
    [void][Gal.W]::GetWindowRect([IntPtr]$x.Hwnd, [ref]$r)
    $vs = [System.Windows.Forms.SystemInformation]::VirtualScreen
    if ($r.R -gt $vs.Left) { $x.Visible = $false; throw "window not off screen: right=$($r.R)" }
}
# Top-level windows of our Excel process (dropdowns are among them).
function OwnWindows {
    $cond = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int]$script:XlPid)
    $A::RootElement.FindAll($Scope::Children, $cond)
}
function SelectTab($root, $name) {
    $ct = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $CT::TabItem)
    foreach ($t in $root.FindAll($Scope::Descendants, $ct)) {
        if ($t.Current.Name -eq $name) { $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); return $true }
    }
    $false
}
function Utf8NoBom($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding($false))) }

$EC = [System.Windows.Automation.ExpandCollapsePattern]::Pattern
$IV = [System.Windows.Automation.InvokePattern]::Pattern
function ById($root, $id) { $root.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::AutomationIdProperty, $id))) }
function ByClass($root, $cls) { $root.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ClassNameProperty, $cls))) }
function Get-CodePoints($s) {
    if ($null -eq $s) { return $null }
    $o = @(); $i = 0
    while ($i -lt $s.Length) {
        if ([char]::IsHighSurrogate($s[$i]) -and $i + 1 -lt $s.Length) { $o += 'U+{0:X4}' -f [char]::ConvertToUtf32($s, $i); $i += 2 }
        else { $o += 'U+{0:X4}' -f [int]$s[$i]; $i += 1 }
    }
    $o -join ' '
}
function Wait-Until([scriptblock] $test, [int] $ms = 3000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) { if (& $test) { return $true }; Start-Sleep -Milliseconds 60 }
    $false
}
# A new text box named $name holding one empty math zone, being edited.
# The command sometimes answers with a text box of its own: that one is
# deleted and it is asked again (as tools/oracle/windows/make-equations.ps1).
function New-EquationBox($x, $s, [string] $name, [int] $n) {
    $box = $s.Shapes.AddTextbox(1, 20 + 330 * ($n % 6), 20 + 110 * [math]::Floor($n / 6), 300, 90)
    $box.Name = $name
    foreach ($try in 1..6) {
        $before = $s.Shapes.Count
        [void]$box.Select()
        $x.CommandBars.ExecuteMso('EquationInsertNew')
        if (Wait-Until { $box.TextFrame2.TextRange.Text -like 'Type equation*' } 1500) { return $box }
        while ($s.Shapes.Count -gt $before) { $s.Shapes($s.Shapes.Count).Delete() }
        [void]$s.Range('A1').Select(); Start-Sleep -Milliseconds 300
    }
    throw "no equation in $name"
}
# The Equation tab's band, with the tab chosen if it is not showing.
function Get-EquationBand($root) {
    foreach ($try in 1..10) {
        $low = ByName $root 'Lower Ribbon'
        if ($low -and (ById $low 'EquationFractionGallery')) { return $low }
        [void](SelectTab $root 'Equation'); Start-Sleep -Milliseconds 400
    }
    throw 'no Equation tab'
}
function Save-Json($path, $obj) { Utf8NoBom $path (($obj | ConvertTo-Json -Depth 12) + "`n") }
