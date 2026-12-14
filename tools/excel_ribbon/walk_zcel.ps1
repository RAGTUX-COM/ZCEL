# Walks the ribbon of a running zcel (by process id) over UI Automation and
# writes one row per element: depth, control type, name, enabled,
# focusable, access key, accelerator, help text, patterns.
param([int]$ProcessId, [string]$Out)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$p = Get-Process -Id $ProcessId
$root = $A::FromHandle($p.MainWindowHandle)
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
function Find($el, $name, $depth) {
  if ($el.Current.Name -eq $name) { return $el }
  if ($depth -gt 6) { return $null }
  $c = $walker.GetFirstChild($el)
  while ($c) { $f = Find $c $name ($depth + 1); if ($f) { return $f }; $c = $walker.GetNextSibling($c) }
  return $null
}
$rows = New-Object System.Collections.Generic.List[string]
function Pat($el) {
  $out = @()
  $o = $null
  if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$o)) { $out += "Invoke" }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$o)) { $out += "Toggle=" + $o.Current.ToggleState }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$o)) { $out += "ExpandCollapse=" + $o.Current.ExpandCollapseState }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$o)) { $out += "Value=" + $o.Current.Value }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$o)) { $out += "SelectionItem=" + $o.Current.IsSelected }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$o)) { $out += "RangeValue" }
  return ($out -join ";")
}
function Walk($el, $depth) {
  $c = $el.Current
  $type = $c.ControlType.ProgrammaticName -replace "ControlType\.", ""
  $help = ($c.HelpText -replace "[\t\r\n]", " ")
  if ($help.Length -gt 80) { $help = $help.Substring(0, 80) }
  $rows.Add((@($depth, $type, $c.Name, $c.IsEnabled, $c.IsKeyboardFocusable, $c.AccessKey, $c.AcceleratorKey, $help, (Pat $el)) -join "`t"))
  $k = $walker.GetFirstChild($el)
  while ($k) { Walk $k ($depth + 1); $k = $walker.GetNextSibling($k) }
}
$ribbon = Find $root "Ribbon" 0
if (-not $ribbon) { throw "no Ribbon element" }
Walk $ribbon 0
# The title bar's buttons too.
$bar = $walker.GetFirstChild($root)
while ($bar) { if ($bar.Current.ControlType.ProgrammaticName -eq "ControlType.TitleBar") { Walk $bar 0 }; $bar = $walker.GetNextSibling($bar) }
[IO.File]::WriteAllLines($Out, $rows)
"rows $($rows.Count)"
