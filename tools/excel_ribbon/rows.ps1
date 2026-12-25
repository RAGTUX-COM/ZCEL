param([string]$Out = (Join-Path $env:TEMP "excel-ribbon\rows"), [int]$Step = 10, [string]$Only = "", [int]$From = 1500, [int]$To = 330)
# Like fold2.ps1, with each control's position: starts its own Excel and,
# for each tab (the contextual ones provoked by selecting a table, a
# PivotTable, a PivotChart, a chart, a picture, a shape, a slicer, a
# timeline, a sparkline and a new equation), narrows the window
# $Step points at a time; at every width where anything in the tab moves
# or resizes it records each group and each control with its place in its
# group (x and y from the group's top-left corner) and its size, in
# physical pixels. The rows of each template in
# crates/zcel/src/ribbon/content.rs are read from this. An "O" line is a
# child of the band that is no group: the button that scrolls it. -From
# and -To are the window's widths in points (1640 is a screen 3840 px
# wide at 175%; under about 225 Excel takes its ribbon away). Closes only
# that Excel, by the process id of its own window, and puts its window
# back where it was first. Sends no keys.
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
function Row($k, $g) {
  $c = $k.Current; $r = $c.BoundingRectangle
  "{0}~{1}~{2}~{3}~{4}~{5}~{6}~{7}" -f $c.LocalizedControlType, $c.Name, $c.ClassName, [int]($r.X - $g.X), [int]($r.Y - $g.Y), [int]$r.Width, [int]$r.Height, $c.IsEnabled
}

$xl = New-Object -ComObject Excel.Application
# Off the screen before it is shown, so that it covers nothing.
$wb = $xl.Workbooks.Add()
$was = @($xl.WindowState, $xl.Left, $xl.Top, $xl.Width, $xl.Height)
$xl.WindowState = -4143
$xl.Left = -4000
$xl.Visible = $true
$hwnd = $xl.Hwnd
Add-Type -Namespace Zr -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
$xpid = 0; [void][Zr.U]::GetWindowThreadProcessId([IntPtr]$hwnd, [ref]$xpid)
$proc = Get-Process -Id $xpid
"excel pid=" + $proc.Id | Out-File "$Out\pid.txt"
try {
  $root = $A::FromHandle([IntPtr]$hwnd)
  $ws = $wb.Worksheets.Item(1)
  $ws.Range("A1").Value2 = "Region"; $ws.Range("B1").Value2 = "Sales"; $ws.Range("C1").Value2 = "Units"; $ws.Range("D1").Value2 = "Day"
  for ($i = 2; $i -le 6; $i++) { $ws.Cells.Item($i,1).Value2 = "R$i"; $ws.Cells.Item($i,2).Value2 = $i*10; $ws.Cells.Item($i,3).Value2 = $i; $ws.Cells.Item($i,4).Value2 = 46000 + $i; $ws.Cells.Item($i,4).NumberFormat = "yyyy-mm-dd" }
  $lo = $ws.ListObjects.Add(1, $ws.Range("A1:D6"), $null, 1)
  $ws.Range("H1:H5").SparklineGroups.Add(1, "B2:C6") | Out-Null
  $chart = $ws.Shapes.AddChart2(-1, 51, 400, 120, 300, 200)
  $png = "$Out\pic.png"
  Add-Type -AssemblyName System.Drawing
  $bmp = New-Object System.Drawing.Bitmap 40,40; $bmp.Save($png); $bmp.Dispose()
  $pic = $ws.Shapes.AddPicture($png, 0, 1, 400, 340, 40, 40)
  $box = $ws.Shapes.AddShape(1, 500, 340, 80, 40)
  $ws2 = $wb.Worksheets.Add()
  $pc = $wb.PivotCaches().Create(1, $lo.Range)
  $pt = $pc.CreatePivotTable($ws2.Range("A3"), "PT1")
  $pt.PivotFields("Region").Orientation = 1
  $pt.AddDataField($pt.PivotFields("Sales")) | Out-Null
  $pchart = $ws2.Shapes.AddChart2(201, 51, 400, 20, 300, 200)
  $pchart.Chart.SetSourceData($pt.TableRange1)
  $slicer = $wb.SlicerCaches.Add2($pt, "Region").Slicers.Add($ws2, [Type]::Missing, "Region", "Region", 240, 20, 144, 180)
  $timeline = $wb.SlicerCaches.Add2($pt, "Day", "Days", 2).Slicers.Add($ws2, [Type]::Missing, "Day", "Day", 240, 200, 260, 110)

  $xl.WindowState = -4143
  $xl.Top = 0; $xl.Left = -4000; $xl.Height = 500
  $plan = @(
    @("Home", "cells"), @("Insert", "cells"), @("Page Layout", "cells"), @("Formulas", "cells"),
    @("Data", "cells"), @("Review", "cells"), @("View", "cells"),
    @("Table Design", "table"), @("PivotTable Analyze", "pivot"), @("Design", "pivot"),
    @("Chart Design", "chart"), @("Format", "chart"), @("Picture Format", "picture"), @("Sparkline", "spark"),
    @("Shape Format", "shape"), @("PivotChart Analyze", "pivotchart"), @("Slicer", "slicer"), @("Timeline", "timeline"),
    @("Equation", "equation")
  )
  $ct = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
  foreach ($p in $plan) {
    $nm = $p[0]
    if ($Only -and $nm -notlike $Only) { continue }
    $xl.Width = $From; Start-Sleep 1
    switch ($p[1]) {
      "cells" { $ws.Activate(); $ws.Range("E10").Select() }
      "table" { $ws.Activate(); $ws.Range("A2").Select() }
      "spark" { $ws.Activate(); $ws.Range("H1").Select() }
      "chart" { $ws.Activate(); $chart.Select() }
      "picture" { $ws.Activate(); $pic.Select() }
      "shape" { $ws.Activate(); $box.Select() }
      "pivot" { $ws2.Activate(); $ws2.Range("A4").Select() }
      "pivotchart" { $ws2.Activate(); $pchart.Select() }
      "slicer" { $ws2.Activate(); $slicer.Shape.Select() }
      "equation" { $ws.Activate(); $ws.Range("E30").Select(); $xl.CommandBars.ExecuteMso("EquationInsertNew") }
      "timeline" { $ws2.Activate(); $timeline.Shape.Select() }
    }
    Start-Sleep 1.5
    $found = $false
    foreach ($t in $root.FindAll($Scope::Descendants, $ct)) {
      if ($t.Current.Name -eq $nm) { $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); $found = $true }
    }
    if (-not $found) { "no tab $nm" | Out-File -Append "$Out\errors.txt"; continue }
    Start-Sleep 1.5
    $w = New-Object System.IO.StreamWriter("$Out\" + ($nm -replace ' ','_') + "-" + $p[1] + ".txt")
    $prev = ""
    for ($pts = $From; $pts -ge $To; $pts -= $Step) {
      $xl.Width = $pts
      Start-Sleep -Milliseconds 500
      $low = ByName $root "Lower Ribbon"
      if ($low -eq $null) { $w.WriteLine("W $pts none"); continue }
      $lr = $low.Current.BoundingRectangle; $rr = $root.Current.BoundingRectangle
      # A window still being laid out has no rectangle yet.
      for ($n = 0; $n -lt 20 -and ($lr.IsEmpty -or $rr.IsEmpty); $n++) {
        Start-Sleep -Milliseconds 250
        $low = ByName $root "Lower Ribbon"
        if ($low -ne $null) { $lr = $low.Current.BoundingRectangle }
        $rr = $root.Current.BoundingRectangle
      }
      if ($lr.IsEmpty -or $rr.IsEmpty) { $w.WriteLine("W $pts none"); continue }
      $og = (Kids $low) | Select-Object -First 1
      $lines = @()
      $sig = ""
      foreach ($o in ((Kids $low) | Select-Object -Skip 1)) { $oc = $o.Current; $or = $oc.BoundingRectangle; $lines += "O~" + $oc.LocalizedControlType + "~" + $oc.Name + "~" + $oc.ClassName + "~" + [int]($or.X - $lr.X) + "~" + [int]$or.Width + "~" + [int]$or.Height }
      foreach ($grp in (Kids $og)) {
        $gc = $grp.Current
        $gr = $gc.BoundingRectangle
        $lines += "G~" + $gc.Name + "~" + [int]($gr.X - $lr.X) + "~" + [int]$gr.Width + "~" + [int]$gr.Height
        foreach ($k in (Kids $grp)) {
          $lines += "C~" + (Row $k $gr)
          if ($k.Current.LocalizedControlType -eq "group") { foreach ($kk in (Kids $k)) { $lines += "c~" + (Row $kk $gr) } }
        }
      }
      $sig = ($lines -join "|")
      if ($sig -ne $prev) {
        $w.WriteLine("W $pts " + [int]$rr.Width + " lower " + [int]($lr.X - $rr.X) + " " + [int]$lr.Width)
        foreach ($l in $lines) { $w.WriteLine($l) }
        $w.Flush()
        $prev = $sig
      }
    }
    $w.Close()
  }
} finally {
  try { $xl.WindowState = -4143; $xl.Left = $was[1]; $xl.Top = $was[2]; $xl.Width = $was[3]; $xl.Height = $was[4]; $xl.WindowState = $was[0] } catch {}
  $wb.Saved = $true
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 3
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
