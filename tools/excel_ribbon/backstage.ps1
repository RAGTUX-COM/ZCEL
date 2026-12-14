param([string]$Out = (Join-Path $env:TEMP "excel-ribbon\fold"))
# Opens the File tab of its own Excel and records the backstage's
# navigation. Closes only that Excel.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$ErrorActionPreference = "Stop"
$A = [System.Windows.Automation.AutomationElement]
$TW = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$Scope = [System.Windows.Automation.TreeScope]
function Kids($e) { $l = @(); $c = $TW.GetFirstChild($e); while ($c -ne $null) { $l += $c; $c = $TW.GetNextSibling($c) }; $l }
function Pats($e) { ($e.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName -replace 'PatternIdentifiers.Pattern','' }) -join ',' }
function DumpDeep($e, $depth, $w, $max) {
  $c = $e.Current; $r = $c.BoundingRectangle
  $w.WriteLine(("  " * $depth) + ("[{0}] '{1}' key='{2}' cls={3} en={4} h={5} w={6} pat={7}" -f $c.LocalizedControlType, $c.Name, $c.AccessKey, $c.ClassName, $c.IsEnabled, $r.Height, $r.Width, (Pats $e)))
  if ($depth -ge $max) { return }
  foreach ($k in (Kids $e)) { DumpDeep $k ($depth + 1) $w $max }
}
$xl = New-Object -ComObject Excel.Application
$xl.Visible = $true
$wb = $xl.Workbooks.Add()
$hwnd = $xl.Hwnd
$proc = (Get-Process | Where-Object { $_.MainWindowHandle -eq $hwnd }) | Select-Object -First 1
try {
  Start-Sleep 3
  $root = $A::FromHandle([IntPtr]$hwnd)
  $c0 = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Ribbon Display Options")
  $rdo = $root.FindFirst($Scope::Descendants, $c0)
  $rdo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  Start-Sleep 2
  $w = New-Object System.IO.StreamWriter("$Out\display-options.txt")
  $all = $A::RootElement.FindAll($Scope::Children, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($m in $all) { if ($m.Current.ProcessId -eq $proc.Id) { DumpDeep $m 0 $w 7 } }
  $w.Close()
  try { $rdo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Collapse() } catch {}
  Start-Sleep 1
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "File Tab")
  $file = $root.FindFirst($Scope::Descendants, $cond)
  $file.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep 3
  $w = New-Object System.IO.StreamWriter("$Out\backstage.txt")
  DumpDeep $root 0 $w 9
  $w.Close()
  $cb = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Back")
  $back = $root.FindFirst($Scope::Descendants, $cb)
  if ($back) { $back.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
  Start-Sleep 2
  # The sparkline tab.
  $ws = $wb.Worksheets.Item(1)
  for ($i = 1; $i -le 4; $i++) { for ($j = 1; $j -le 5; $j++) { $ws.Cells.Item($i, $j).Value2 = $i * $j } }
  $ws.Range("F1:F4").SparklineGroups.Add(1, "A1:E4") | Out-Null
  $ws.Range("F1").Select(); Start-Sleep 2
  $ct = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
  foreach ($t in $root.FindAll($Scope::Descendants, $ct)) {
    if ($t.Current.Name -like "Sparkline*") {
      $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 2
      $w = New-Object System.IO.StreamWriter("$Out\sparkline-tab.txt")
      $w.WriteLine("TAB '" + $t.Current.Name + "' key=" + $t.Current.AccessKey)
      $cl = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Lower Ribbon")
      DumpDeep ($root.FindFirst($Scope::Descendants, $cl)) 0 $w 6
      $w.Close()
    }
  }
} finally {
  $wb.Saved = $true
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 3
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
