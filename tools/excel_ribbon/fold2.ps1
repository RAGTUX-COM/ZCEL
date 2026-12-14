param([string]$Out = (Join-Path $env:TEMP "excel-ribbon\fold2"))
# Starts its own Excel and, for each tab (the contextual ones provoked by
# selecting a table, a PivotTable, a chart and a sparkline), narrows the
# window step by step; at every width where a group changes it records
# every control of the tab with its size. Closes only that Excel.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$A = [System.Windows.Automation.AutomationElement]
$TW = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$Scope = [System.Windows.Automation.TreeScope]
function Kids($e) { $l = @(); $c = $TW.GetFirstChild($e); while ($c -ne $null) { $l += $c; $c = $TW.GetNextSibling($c) }; $l }
function ByName($root, $name) {
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)
  $root.FindFirst($Scope::Descendants, $cond)
}
function Row($k) {
  $c = $k.Current; $r = $c.BoundingRectangle
  "{0}~{1}~{2}~{3}~{4}" -f $c.LocalizedControlType, $c.Name, $c.ClassName, [int]$r.Height, [int]$r.Width
}

$xl = New-Object -ComObject Excel.Application
$xl.Visible = $true
$wb = $xl.Workbooks.Add()
$hwnd = $xl.Hwnd
$proc = (Get-Process | Where-Object { $_.MainWindowHandle -eq $hwnd }) | Select-Object -First 1
"excel pid=" + $proc.Id | Out-File "$Out\pid.txt"
try {
  $root = $A::FromHandle([IntPtr]$hwnd)
  $ws = $wb.Worksheets.Item(1)
  $ws.Range("A1").Value2 = "Region"; $ws.Range("B1").Value2 = "Sales"; $ws.Range("C1").Value2 = "Units"
  for ($i = 2; $i -le 6; $i++) { $ws.Cells.Item($i,1).Value2 = "R$i"; $ws.Cells.Item($i,2).Value2 = $i*10; $ws.Cells.Item($i,3).Value2 = $i }
  $lo = $ws.ListObjects.Add(1, $ws.Range("A1:C6"), $null, 1)
  $ws.Range("H1:H5").SparklineGroups.Add(1, "B2:C6") | Out-Null
  $chart = $ws.Shapes.AddChart2(-1, 51, 400, 120, 300, 200)
  $ws2 = $wb.Worksheets.Add()
  $pc = $wb.PivotCaches().Create(1, $lo.Range)
  $pt = $pc.CreatePivotTable($ws2.Range("A3"), "PT1")
  $pt.PivotFields("Region").Orientation = 1
  $pt.AddDataField($pt.PivotFields("Sales")) | Out-Null

  $xl.WindowState = -4143
  $xl.Top = 0; $xl.Left = 0; $xl.Height = 500
  $plan = @(
    @("Home", "cells"), @("Insert", "cells"), @("Page Layout", "cells"), @("Formulas", "cells"),
    @("Data", "cells"), @("Review", "cells"), @("View", "cells"),
    @("Table Design", "table"), @("PivotTable Analyze", "pivot"), @("Design", "pivot"),
    @("Chart Design", "chart"), @("Sparkline", "spark")
  )
  $ct = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
  foreach ($p in $plan) {
    $nm = $p[0]
    $xl.Width = 1500; Start-Sleep 1
    switch ($p[1]) {
      "cells" { $ws.Activate(); $ws.Range("E10").Select() }
      "table" { $ws.Activate(); $ws.Range("A2").Select() }
      "spark" { $ws.Activate(); $ws.Range("H1").Select() }
      "chart" { $ws.Activate(); $chart.Select() }
      "pivot" { $ws2.Activate(); $ws2.Range("A4").Select() }
    }
    Start-Sleep 1.5
    $found = $false
    foreach ($t in $root.FindAll($Scope::Descendants, $ct)) {
      if ($t.Current.Name -eq $nm) { $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); $found = $true }
    }
    if (-not $found) { "no tab $nm" | Out-File -Append "$Out\errors.txt"; continue }
    Start-Sleep 1.5
    $w = New-Object System.IO.StreamWriter("$Out\" + ($nm -replace ' ','_') + ".txt")
    $prev = ""
    for ($pts = 1500; $pts -ge 330; $pts -= 20) {
      $xl.Width = $pts
      Start-Sleep -Milliseconds 600
      $low = ByName $root "Lower Ribbon"
      if ($low -eq $null) { $w.WriteLine("W $pts none"); continue }
      $og = (Kids $low) | Select-Object -First 1
      $lines = @()
      $sig = ""
      foreach ($grp in (Kids $og)) {
        $gc = $grp.Current
        $sig += $gc.Name + ":" + [int]($gc.BoundingRectangle.Width / 6) + ";"
        $lines += "G~" + $gc.Name + "~" + [int]$gc.BoundingRectangle.Width
        foreach ($k in (Kids $grp)) {
          $lines += "C~" + (Row $k)
          if ($k.Current.LocalizedControlType -eq "group") { foreach ($kk in (Kids $k)) { $lines += "c~" + (Row $kk) } }
        }
      }
      if ($sig -ne $prev) {
        $w.WriteLine("W $pts " + [int]$root.Current.BoundingRectangle.Width)
        foreach ($l in $lines) { $w.WriteLine($l) }
        $prev = $sig
      }
    }
    $w.Close()
  }
} finally {
  $wb.Saved = $true
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 3
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
