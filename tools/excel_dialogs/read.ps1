# Opens Excel's dialogs one by one in an Excel of its own; helper.ps1,
# in a process of its own, reads each and closes it. Sends no keys.
param([string] $Out, [string] $Only = "")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace Zd -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
$xl = New-Object -ComObject Excel.Application
$xl.Visible = $true
$hwnd = $xl.Hwnd
$xpid = 0; [void][Zd.U]::GetWindowThreadProcessId([IntPtr]$hwnd, [ref]$xpid)
$proc = Get-Process -Id $xpid
"excel pid=$xpid" | Out-File "$Out\pid.txt"
$log = "$Out\dialogs.txt"; $stop = "$Out\stop.flag"
Remove-Item -LiteralPath $stop -ErrorAction SilentlyContinue
$helper = Start-Process powershell -ArgumentList "-NoProfile","-ExecutionPolicy","Bypass","-File","`"$PSScriptRoot\helper.ps1`"","-ExcelPid",$xpid,"-Log","`"$log`"","-Stop","`"$stop`"" -PassThru -WindowStyle Hidden
"helper pid=$($helper.Id)" | Out-File -Append "$Out\pid.txt"
try {
  $wb = $xl.Workbooks.Add()
  $ws = $wb.Worksheets.Item(1)
  $ws.Range("A1").Value2 = "Region"; $ws.Range("B1").Value2 = "Sales"; $ws.Range("C1").Value2 = "Units"
  for ($i = 2; $i -le 6; $i++) { $ws.Cells.Item($i,1).Value2 = "R$i"; $ws.Cells.Item($i,2).Value2 = $i*10; $ws.Cells.Item($i,3).Value2 = $i }
  $ws.Range("E1").Formula = "=SUM(B2:B6)"
  $ws.Range("E2").Formula = "=1/0"
  $chart = $ws.Shapes.AddChart2(-1, 51, 400, 120, 300, 200)
  $ws2 = $wb.Worksheets.Add()
  Start-Sleep 2
  # name, how, what, where
  $plan = @(
    @("Advanced Filter","dlg",370,"data"), @("Remove Duplicates","mso","RemoveDuplicates","data"),
    @("Text to Columns","dlg",422,"col"), @("Consolidate","dlg",191,"blank"), @("Subtotal","dlg",398,"data"),
    @("Group","mso","OutlineGroup","cell"), @("Ungroup","mso","OutlineUngroup","cell"), @("Outline Settings","dlg",142,"data"),
    @("Goal Seek","dlg",198,"formula"), @("Data Table","dlg",41,"data"), @("Scenario Manager","dlg",305,"data"),
    @("Scenario Add","dlg",307,"data"),
    @("Series","dlg",40,"data"), @("Go To Special","dlg",132,"data"), @("Go To","dlg",63,"data"),
    @("Zoom","dlg",256,"data"), @("Custom Views","dlg",493,"data"), @("Arrange Windows","dlg",12,"data"),
    @("Move or Copy","dlg",282,"data"), @("Insert","dlg",55,"cell"), @("Delete","dlg",54,"cell"),
    @("Standard Width","dlg",472,"data"), @("Unhide Sheet","dlg",384,"hidden"),
    @("Create Names","dlg",62,"data"), @("Paste Name","dlg",58,"named"), @("Apply Names","dlg",133,"named"),
    @("Insert Function","dlg",450,"blank"), @("Evaluate Formula","dlg",709,"formula"), @("Error Checking","dlg",732,"error"),
    @("Style","dlg",212,"data"), @("Define Style","dlg",229,"data"),
    @("Theme Colors","mso","ThemeColorsCreateNew","data"), @("Theme Fonts","mso","ThemeFontsCreateNew","data"),
    @("New Formatting Rule","mso","ConditionalFormattingNewRule","data"), @("Rules Manager","dlg",583,"data"),
    @("Forecast Sheet","mso","ForecastSheetCreate","data"),
    @("AutoCorrect","dlg",485,"data"), @("Custom Lists","dlg",458,"data"),
    @("Add Trendline","dlg",350,"chart"), @("Move Chart","dlg",527,"chart"), @("Chart Type","dlg",526,"chart"), @("Select Data","dlg",540,"chart"),
    @("Fill Across Worksheets","dlg",200,"grouped"),
    @("Document Inspector","dlg",862,"data"), @("Compatibility Checker","mso","CompatibilityChecker","data"),
    @("Workbook Statistics","mso","WorkbookStatistics","data"),
    @("Data Validation","dlg",525,"cell"), @("Name Manager","dlg",977,"data"), @("New Name","dlg",978,"data"),
    @("Sort","dlg",39,"data"), @("Paste Special","dlg",53,"copied"), @("Format Cells","dlg",42,"data"),
    @("Row Height","dlg",127,"data"), @("Column Width","dlg",47,"data"),
    @("Protect Sheet","dlg",28,"data"), @("Protect Workbook","dlg",417,"data"),
    @("Page Setup","dlg",7,"data"), @("Find","dlg",64,"data"), @("Replace","dlg",130,"data"),
    @("Insert Hyperlink","dlg",596,"cell"), @("Create Table","dlg",796,"data"),
    @("Sparklines","dlg",1133,"blank"), @("Calculation Options","dlg",318,"data"),
    @("More Colors","dlg",223,"data"), @("Options","skip",0,"data")
  )
  foreach ($p in $plan) {
    if ($Only -and $p[0] -notlike $Only) { continue }
    if ($p[1] -eq "skip") { continue }
    try {
      $ws.Activate()
      switch ($p[3]) {
        "data" { $ws.Range("A2").Select() }
        "cell" { $ws.Range("B3").Select() }
        "col" { $ws.Range("A1:A6").Select() }
        "blank" { $ws.Range("H10").Select() }
        "formula" { $ws.Range("E1").Select() }
        "error" { $ws.Range("E2").Select() }
        "chart" { $chart.Select() }
        "hidden" { $ws2.Visible = 0; $ws.Range("A2").Select() }
        "named" { $wb.Names.Add("Total", "=Sheet1!`$E`$1") | Out-Null; $ws.Range("H10").Select() }
        "copied" { $ws.Range("A2:B3").Copy() | Out-Null; $ws.Range("H10").Select() }
        "grouped" { $ws2.Visible = -1; $wb.Worksheets.Item(@(1,2)).Select(); $ws.Range("A2:B3").Select() }
      }
    } catch { Add-Content $log "setup failed`t$($p[0])`t$_" }
    Add-Content -LiteralPath $log -Value "open`t$($p[0])" -Encoding utf8
    try {
      if ($p[1] -eq "dlg") { [void]$xl.Dialogs.Item($p[2]).Show() } else { $xl.CommandBars.ExecuteMso($p[2]) }
    } catch { Add-Content -LiteralPath $log -Value "open failed`t$($p[0])`t$($_.Exception.Message)" -Encoding utf8 }
    Start-Sleep -Milliseconds 1800
    if ($p[3] -eq "grouped") { try { $ws.Select() } catch {} }
  }
} finally {
  New-Item -ItemType File -Force $stop | Out-Null
  Start-Sleep 1
  try { $wb.Saved = $true } catch {}
  $xl.DisplayAlerts = $false
  try { $xl.Quit() } catch {}
  [System.Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null
  Start-Sleep 3
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
  if (-not $helper.HasExited) { Stop-Process -Id $helper.Id -Force }
}
