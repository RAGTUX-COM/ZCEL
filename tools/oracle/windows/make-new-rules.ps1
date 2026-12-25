# Has Excel for Windows make new-rules.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): the rule its New
# Formatting Rule dialog makes for each rule type that needs nothing typed,
# with OK pressed on the dialog as it opens (no format set):
#
#   pwsh tools/oracle/windows/make-new-rules.ps1 [-Out dir] [-Log file]
#
#   A1:A7  Format all cells based on their values (the 2-colour scale)
#   B1:B7  Format only top or bottom ranked values
#   C1:C7  Format only values that are above or below average
#   D1:D7  Format only unique or duplicate values
#
# The dialog has no object model: Excel opens it (ExecuteMso, which waits
# for it to close) while a second copy of this script, started with
# -Helper, selects the rule type and presses OK through UI Automation.
# With -Log the helper also writes every control of each page there (type,
# name, value, access key, rectangle in physical pixels), which is where
# the words and measures of zcel's dialog were read. Neither the type
# "Format only cells that contain" nor "Use a formula" is made here: they
# want a value typed, and the dialog's reference boxes and drop-down lists
# take none through UI Automation, hidden or shown.
# Excel stamps the account's name in the file: scrub it with scrub.py
# before committing. PowerShell 7 and Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Log,
    [int] $Helper
)
$ErrorActionPreference = 'Stop'
$types = @(
    'Format all cells based on their values',
    'Format only top or bottom ranked values',
    'Format only values that are above or below average',
    'Format only unique or duplicate values'
)

if ($Helper) {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $A = [System.Windows.Automation.AutomationElement]
    $Scope = [System.Windows.Automation.TreeScope]
    $Kind = [System.Windows.Automation.ControlType]
    $ofExcel = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, $Helper)
    function Say($s) { if ($Log) { Add-Content -LiteralPath $Log -Value $s -Encoding utf8 } }
    # A list item's name starts with an arrow and may end with a NUL.
    function Plain([string] $s) { $s.Replace([string][char]0, '').Trim() -replace '^[^\w(%]+', '' }
    function Find-Dialog {
        foreach ($w in $A::RootElement.FindAll($Scope::Children, $ofExcel)) {
            if ($w.Current.ClassName -like 'NUIDialog*') { return $w }
        }
    }
    function Find-Named($root, $type, $name) {
        $ofType = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)
        foreach ($e in $root.FindAll($Scope::Descendants, $ofType)) { if ((Plain $e.Current.Name) -eq $name) { return $e } }
    }
    function Get-Pattern($e, $pattern) { $o = $null; if ($e.TryGetCurrentPattern($pattern, [ref] $o)) { $o } }
    foreach ($type in $types) {
        $dialog = $null
        for ($i = 0; $i -lt 300 -and -not $dialog; $i++) { $dialog = Find-Dialog; if (-not $dialog) { Start-Sleep -Milliseconds 100 } }
        if (-not $dialog) { Say "no dialog for: $type"; exit 1 }
        Start-Sleep -Milliseconds 300
        $item = Find-Named $dialog $Kind::ListItem $type
        (Get-Pattern $item ([System.Windows.Automation.SelectionItemPattern]::Pattern)).Select()
        Start-Sleep -Milliseconds 300
        Say "page`t$type"
        foreach ($e in $dialog.FindAll($Scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
            $c = $e.Current
            $value = Get-Pattern $e ([System.Windows.Automation.ValuePattern]::Pattern)
            $r = $c.BoundingRectangle
            $at = if ([double]::IsInfinity($r.Width)) { '' } else { "$([int] $r.X),$([int] $r.Y),$([int] $r.Width),$([int] $r.Height)" }
            Say "  $($c.ControlType.ProgrammaticName -replace 'ControlType\.', '')`t$(Plain $c.Name)`t$(if ($value) { $value.Current.Value })`t$($c.AccessKey)`t$at"
        }
        $ok = Find-Named $dialog $Kind::Button 'OK'
        (Get-Pattern $ok ([System.Windows.Automation.InvokePattern]::Pattern)).Invoke()
        for ($i = 0; $i -lt 50 -and (Find-Dialog); $i++) { Start-Sleep -Milliseconds 100 }
    }
    exit 0
}

$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
if ($Log) { $Log = [IO.Path]::GetFullPath($Log); Remove-Item -LiteralPath $Log -ErrorAction SilentlyContinue }
. "$PSScriptRoot\own-excel.ps1"
Assert-OnScreen 'opens dialogs of Excel, which stand on the desktop though Excel is hidden'
$x = Start-OwnExcel -Seconds 240
try {
    $book = $x.Workbooks.Add()
    $sheet = $book.Sheets(1)
    foreach ($r in 1..7) { foreach ($c in 1..$types.Count) { $sheet.Cells($r, $c).Value2 = ($r - 3) * 10 } }
    $helperArgs = @('-NoProfile', '-File', $PSCommandPath, '-Helper', $script:OwnExcelPid)
    if ($Log) { $helperArgs += @('-Log', $Log) }
    $driver = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList $helperArgs
    foreach ($c in 1..$types.Count) {
        $column = [char] (64 + $c)
        $sheet.Range("${column}1:${column}7").Select() | Out-Null
        # Returns when the helper has closed the dialog.
        $x.CommandBars.ExecuteMso('ConditionalFormattingNewRule')
        Start-Sleep -Milliseconds 500
    }
    $driver.WaitForExit(10000) | Out-Null
    $made = $sheet.Cells.FormatConditions.Count
    if ($made -ne $types.Count) { throw "the dialog made $made rules, not $($types.Count)" }
    $path = Join-Path $Out 'new-rules.xlsx'
    Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
    $book.SaveAs($path, 51)
    "wrote $path"
} finally {
    if ($driver -and -not $driver.HasExited) { Stop-Process -Id $driver.Id -Force -Confirm:$false }
    Stop-OwnExcel $x
}
