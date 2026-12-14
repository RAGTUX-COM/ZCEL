param([string]$Out = (Join-Path $env:TEMP "excel-ribbon\out"), [string]$Only = "")
# Walks Excel's ribbon through UI Automation. Starts its own Excel over COM,
# dumps every tab, closes only that Excel.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$A = [System.Windows.Automation.AutomationElement]
$TW = [System.Windows.Automation.TreeWalker]::ControlViewWalker

function Get-Patterns($e) {
  $p = @()
  foreach ($pat in $e.GetSupportedPatterns()) { $p += $pat.ProgrammaticName -replace 'PatternIdentifiers.Pattern','' }
  ($p -join ',')
}
function Get-State($e) {
  $s = ""
  try { $t = $e.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern); $s += "toggle=" + $t.Current.ToggleState + ";" } catch {}
  try { $x = $e.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern); $s += "expand=" + $x.Current.ExpandCollapseState + ";" } catch {}
  try { $v = $e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern); $s += "value=" + $v.Current.Value + ";" } catch {}
  $s
}
function Dump($e, $depth, $w) {
  $c = $e.Current
  $r = $c.BoundingRectangle
  $line = ("  " * $depth) + ("[{0}] '{1}' key='{2}' cls={3} en={4} h={5} w={6} pat={7} st={8} help='{9}'" -f `
    $c.LocalizedControlType, $c.Name, $c.AccessKey, $c.ClassName, $c.IsEnabled, [int]$r.Height, [int]$r.Width, (Get-Patterns $e), (Get-State $e), $c.HelpText)
  $w.WriteLine($line)
  if ($depth -gt 12) { return }
  # Do not walk into gallery item lists beyond a count.
  $isList = $c.ControlType -eq [System.Windows.Automation.ControlType]::List
  $ch = $TW.GetFirstChild($e); $n = 0
  while ($ch -ne $null) {
    $n++
    if ($isList -and $n -gt 3) { $w.WriteLine(("  " * ($depth+1)) + "...more items"); break }
    Dump $ch ($depth + 1) $w
    $ch = $TW.GetNextSibling($ch)
  }
}

$xl = New-Object -ComObject Excel.Application
$xl.Visible = $true
$wb = $xl.Workbooks.Add()
$xl.WindowState = -4137  # maximized
$hwnd = $xl.Hwnd
$proc = (Get-Process | Where-Object { $_.MainWindowHandle -eq $hwnd }) | Select-Object -First 1
"excel pid=" + $proc.Id + " hwnd=" + $hwnd | Out-File "$Out\pid.txt"
Start-Sleep 3
$root = $A::FromHandle([IntPtr]$hwnd)

function Find-Tabs {
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
  $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
}
function Find-Lower {
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Lower Ribbon")
  $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
}
function Dump-AllTabs($prefix) {
  $tabs = Find-Tabs
  $names = @(); foreach ($t in $tabs) { $names += ($t.Current.Name + "|" + $t.Current.AccessKey) }
  $names -join "`n" | Out-File "$Out\$prefix-tablist.txt"
  foreach ($t in $tabs) {
    $nm = $t.Current.Name
    if ($Only -and $nm -notlike $Only) { continue }
    if ($nm -eq "File") { continue }
    try { $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select() } catch { continue }
    Start-Sleep -Milliseconds 1500
    $low = Find-Lower
    $safe = ($nm -replace '[^A-Za-z0-9]','_')
    $w = New-Object System.IO.StreamWriter("$Out\$prefix-$safe.txt")
    $w.WriteLine("TAB '" + $nm + "' key=" + $t.Current.AccessKey)
    if ($low -ne $null) { Dump $low 0 $w } else { $w.WriteLine("no lower ribbon") }
    $w.Close()
  }
}

try {
  # Plain workbook with some data.
  $ws = $wb.Worksheets.Item(1)
  $ws.Range("A1").Value2 = "Region"; $ws.Range("B1").Value2 = "Sales"; $ws.Range("C1").Value2 = "Units"
  for ($i = 2; $i -le 6; $i++) { $ws.Cells.Item($i,1).Value2 = "R$i"; $ws.Cells.Item($i,2).Value2 = $i*10; $ws.Cells.Item($i,3).Value2 = $i }
  $ws.Range("A1").Select()
  Dump-AllTabs "base"
  # Whole window dump for the File tab / backstage and the QAT etc.
  $w = New-Object System.IO.StreamWriter("$Out\window-top.txt")
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Ribbon")
  $rib = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
  if ($rib) { Dump $rib 0 $w }
  $w.Close()

  # Table.
  $lo = $ws.ListObjects.Add(1, $ws.Range("A1:C6"), $null, 1)
  $ws.Range("A2").Select(); Start-Sleep 1
  Dump-AllTabs "table"
  # Chart.
  $sh = $ws.Shapes.AddChart2(-1, 51, 300, 20, 300, 200)
  $sh.Select(); Start-Sleep 1
  Dump-AllTabs "chart"
  # Pivot.
  $ws2 = $wb.Worksheets.Add()
  $pc = $wb.PivotCaches().Create(1, $lo.Range)
  $pt = $pc.CreatePivotTable($ws2.Range("A3"), "PT1")
  $pt.PivotFields("Region").Orientation = 1
  $pt.AddDataField($pt.PivotFields("Sales")) | Out-Null
  $ws2.Range("A4").Select(); Start-Sleep 1
  Dump-AllTabs "pivot"
  # Picture: draw a rectangle bitmap via a generated file.
  $png = "$Out\pic.png"
  Add-Type -AssemblyName System.Drawing
  $bmp = New-Object System.Drawing.Bitmap 40,40; $bmp.Save($png); $bmp.Dispose()
  $pic = $ws2.Shapes.AddPicture($png, 0, 1, 300, 50, 40, 40)
  $pic.Select(); Start-Sleep 1
  Dump-AllTabs "picture"
} finally {
  $wb.Saved = $true
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 2
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
