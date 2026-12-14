param([string]$Out = (Join-Path $env:TEMP "excel-ribbon\fold"))
# Starts its own Excel, records the backstage, the picture tab, the ribbon
# display options, then narrows the window step by step on each tab and
# records how each group is shown. Closes only that Excel.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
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
function Pats($e) { ($e.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName -replace 'PatternIdentifiers.Pattern','' }) -join ',' }
function DumpDeep($e, $depth, $w, $max) {
  $c = $e.Current; $r = $c.BoundingRectangle
  $w.WriteLine(("  " * $depth) + ("[{0}] '{1}' key='{2}' cls={3} en={4} h={5} w={6} pat={7}" -f $c.LocalizedControlType, $c.Name, $c.AccessKey, $c.ClassName, $c.IsEnabled, [int]$r.Height, [int]$r.Width, (Pats $e)))
  if ($depth -ge $max) { return }
  foreach ($k in (Kids $e)) { DumpDeep $k ($depth + 1) $w $max }
}

$xl = New-Object -ComObject Excel.Application
$xl.Visible = $true
$wb = $xl.Workbooks.Add()
$hwnd = $xl.Hwnd
$proc = (Get-Process | Where-Object { $_.MainWindowHandle -eq $hwnd }) | Select-Object -First 1
"excel pid=" + $proc.Id | Out-File "$Out\pid.txt"
try {
  $xl.WindowState = -4137
  Start-Sleep 3
  $root = $A::FromHandle([IntPtr]$hwnd)
  $g = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero)
  "dpiX=" + $g.DpiX + " maxwidth_pt=" + $xl.Width + " rootwidth_px=" + $root.Current.BoundingRectangle.Width | Out-File "$Out\scale.txt"

  # The picture tab.
  $ws = $wb.Worksheets.Item(1)
  $png = "$Out\pic.png"
  $bmp = New-Object System.Drawing.Bitmap 64,64
  $gr = [System.Drawing.Graphics]::FromImage($bmp); $gr.Clear([System.Drawing.Color]::SteelBlue); $gr.Dispose()
  $bmp.Save($png, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  $pic = $ws.Shapes.AddPicture($png, 0, 1, 200, 50, 64, 64)
  $pic.Select(); Start-Sleep 2
  $cond = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
  $tabs = $root.FindAll($Scope::Descendants, $cond)
  foreach ($t in $tabs) {
    if ($t.Current.Name -like "*Picture*" -or $t.Current.Name -eq "Shape Format") {
      $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 2
      $w = New-Object System.IO.StreamWriter("$Out\picture-tab.txt")
      $w.WriteLine("TAB '" + $t.Current.Name + "' key=" + $t.Current.AccessKey)
      DumpDeep (ByName $root "Lower Ribbon") 0 $w 6
      $w.Close()
    }
  }
  $ws.Range("A1").Select(); Start-Sleep 1

  # Ribbon display options menu.
  $rdo = ByName $root "Ribbon Display Options"
  if ($rdo) {
    $rdo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand(); Start-Sleep 1.5
    $desk = $A::RootElement
    $w = New-Object System.IO.StreamWriter("$Out\display-options.txt")
    $menus = $desk.FindAll($Scope::Children, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($m in $menus) { if ($m.Current.ProcessId -eq $proc.Id -and $m.Current.ClassName -ne "XLMAIN") { DumpDeep $m 0 $w 8 } }
    $w.Close()
    try { $rdo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Collapse() } catch {}
    Start-Sleep 1
  }

  # Folding.
  $xl.WindowState = -4143
  $xl.Top = 0; $xl.Left = 0
  $xl.Height = 500
  $names = @("Home","Insert","Page Layout","Formulas","Data","Review","View")
  foreach ($nm in $names) {
    $tabs = $root.FindAll($Scope::Descendants, $cond)
    foreach ($t in $tabs) { if ($t.Current.Name -eq $nm) { $t.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select() } }
    Start-Sleep 1.5
    $w = New-Object System.IO.StreamWriter("$Out\fold-" + ($nm -replace ' ','_') + ".txt")
    for ($pt = 1500; $pt -ge 330; $pt -= 15) {
      $xl.Width = $pt
      Start-Sleep -Milliseconds 700
      $low = ByName $root "Lower Ribbon"
      $wpx = [int]$root.Current.BoundingRectangle.Width
      $line = "pt=$pt px=$wpx"
      if ($low -eq $null) { $w.WriteLine($line + " no-ribbon"); continue }
      $og = (Kids $low) | Select-Object -First 1
      foreach ($grp in (Kids $og)) {
        $gc = $grp.Current
        $ks = Kids $grp
        $L = 0; $S = 0; $other = ""
        foreach ($k in $ks) {
          $h = [int]$k.Current.BoundingRectangle.Height
          if ($k.Current.ClassName -eq "NetUISimpleButton" -and $h -le 30) { continue }
          if ($h -ge 100) { $L++ } else { $S++ }
        }
        $folded = ""
        if ($ks.Count -eq 1 -and $ks[0].Current.Name -eq $gc.Name -and ($ks[0].Current.ClassName -like "*Anchor*" -or $ks[0].Current.LocalizedControlType -eq "menu item")) { $folded = "F" }
        $line += " | " + $gc.Name + ":" + [int]$gc.BoundingRectangle.Width + ":L$L" + "S$S" + $folded
      }
      $w.WriteLine($line)
      if ($pt -eq 1500 -or $pt -eq 900 -or $pt -eq 600) {
        $dw = New-Object System.IO.StreamWriter("$Out\deep-" + ($nm -replace ' ','_') + "-$pt.txt")
        DumpDeep $low 0 $dw 4
        $dw.Close()
      }
    }
    $w.Close()
  }
  # The collapsed ribbon: Ctrl+F1 equivalent through COM.
  $xl.WindowState = -4137; Start-Sleep 1
  $xl.ExecuteExcel4Macro('SHOW.TOOLBAR("Ribbon",False)') | Out-Null
  Start-Sleep 1.5
  $w = New-Object System.IO.StreamWriter("$Out\ribbon-hidden.txt")
  DumpDeep (ByName $root "Ribbon") 0 $w 3
  $w.Close()
  $xl.ExecuteExcel4Macro('SHOW.TOOLBAR("Ribbon",True)') | Out-Null
} finally {
  $wb.Saved = $true
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 3
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
