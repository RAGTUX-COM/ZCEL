# Asks Excel which PivotTables it recommends for each list of
# crates/zcel_core/tests/fixtures/recommended-pivots.txt and says where the
# answers are not those the file has. Excel has no API for them, so the
# dialog (Insert > Recommended PivotTables) is opened, read over UI
# Automation and cancelled.
#
#   pwsh tools/oracle/windows/measure-recommended-pivots.ps1 [-Like h-*]
param([string] $Like = '*', [int] $Seconds = 3000)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

# ---- The lists -------------------------------------------------------------

$digits = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'
$fixture = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\fixtures\recommended-pivots.txt"

# The cells of a column: the file has a number for what each one holds.
function Read-Cells([string] $kind, [string] $text) {
    $numbers = if ($text.StartsWith('* ')) {
        0..([int]$text.Substring(2) - 1)
    } elseif ($text.StartsWith('2:')) {
        for ($i = 2; $i -lt $text.Length; $i += 2) {
            if ($text[$i] -eq '-') { -1 }
            else { $digits.IndexOf($text[$i]) * 62 + $digits.IndexOf($text[$i + 1]) }
        }
    } else {
        foreach ($c in $text.ToCharArray()) { $digits.IndexOf($c) }
    }
    foreach ($n in $numbers) {
        if ($n -lt 0) { $null }
        elseif ($kind -eq 'text') { 'Item{0:d4}' -f $n }
        elseif ($kind -eq 'whole') { [double](100 + $n) }
        else { 100.25 + $n }
    }
}

$lists = @(foreach ($part in ((Get-Content -Raw -LiteralPath $fixture) -split '(?m)^= ' | Select-Object -Skip 1)) {
    $lines = @($part -split "`r?`n" | Where-Object { $_ })
    $name = ($lines[0] -split ' ')[0]
    if ($name -notlike $Like) { continue }
    $captions = @($lines | Where-Object { $_.StartsWith('> ') } | ForEach-Object { $_.Substring(2) })
    $columns = @($lines | Select-Object -Skip (1 + $captions.Count) | ForEach-Object {
        $p = $_ -split ' \| '
        @{ heading = $p[0]; format = $p[2]; cells = @(Read-Cells $p[1] $p[3]) }
    })
    @{ name = $name; captions = $captions; columns = $columns }
})

# ---- The dialog, read by a thread of its own: opening it blocks -------------

$read = {
    param($sync)
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $Element = [System.Windows.Automation.AutomationElement]
    $Scope = [System.Windows.Automation.TreeScope]
    $Types = [System.Windows.Automation.ControlType]
    function Condition($property, $value) {
        New-Object System.Windows.Automation.PropertyCondition($property, $value)
    }
    $mine = Condition $Element::ProcessIdProperty ([int]$sync.pid)
    $item = Condition $Element::ControlTypeProperty $Types::ListItem
    $text = Condition $Element::ControlTypeProperty $Types::Text
    $button = Condition $Element::ControlTypeProperty $Types::Button
    while (-not $sync.stop) {
        if (-not $sync.go) { Start-Sleep -Milliseconds 30; continue }
        try {
            $dialog = $null
            for ($n = 0; $n -lt 250 -and -not $dialog; $n++) {
                Start-Sleep -Milliseconds 100
                foreach ($w in $Element::RootElement.FindAll($Scope::Children, $mine)) {
                    if ($w.Current.ClassName -like 'NUIDialog*') { $dialog = $w }
                }
            }
            if (-not $dialog) { throw 'no dialog' }
            # The items come one after another.
            $items = @(); $same = 0
            for ($n = 0; $n -lt 60 -and $same -lt 3; $n++) {
                Start-Sleep -Milliseconds 150
                $now = @($dialog.FindAll($Scope::Descendants, $item))
                $settled = $now.Count -gt 0 -or $n -gt 12
                $same = if ($now.Count -eq $items.Count -and $settled) { $same + 1 } else { 0 }
                $items = $now
            }
            # The list cuts long captions short; the one chosen is in full.
            $sync.captions = @(foreach ($i in $items) {
                $i.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
                Start-Sleep -Milliseconds 120
                ($dialog.FindAll($Scope::Descendants, $text) | ForEach-Object { $_.Current.Name }) -join ' | '
            })
            foreach ($b in $dialog.FindAll($Scope::Descendants, $button)) {
                if ($b.Current.Name -eq 'Cancel') {
                    $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                    break
                }
            }
        } catch { $sync.problem = "$_" }
        $sync.go = $false
    }
}

$sync = [hashtable]::Synchronized(@{ stop = $false; go = $false })
$excel = Start-OwnExcel -Seconds $Seconds
$reader = $null
$asExpected = 0
try {
    $excel.Visible = $true
    $excel.DisplayAlerts = $false
    $sync.pid = $OwnExcelPid
    $reader = [powershell]::Create()
    [void]$reader.AddScript($read).AddArgument($sync)
    $running = $reader.BeginInvoke()
    $book = $excel.Workbooks.Add()
    foreach ($list in $lists) {
        $sheet = $book.Sheets.Add()
        $rows = $list.columns[0].cells.Count
        $cols = $list.columns.Count
        $values = New-Object 'object[,]' ($rows + 1), $cols
        for ($c = 0; $c -lt $cols; $c++) {
            $values[0, $c] = $list.columns[$c].heading
            for ($r = 0; $r -lt $rows; $r++) { $values[($r + 1), $c] = $list.columns[$c].cells[$r] }
        }
        $sheet.Range($sheet.Cells(1, 1), $sheet.Cells($rows + 1, $cols)).Value2 = $values
        for ($c = 0; $c -lt $cols; $c++) {
            $format = $list.columns[$c].format
            if ($format) {
                $sheet.Range($sheet.Cells(2, $c + 1), $sheet.Cells($rows + 1, $c + 1)).NumberFormat = $format
            }
        }
        [void]$sheet.Range('A2').Select()
        $sync.captions = @(); $sync.problem = $null; $sync.go = $true
        $excel.CommandBars.ExecuteMso('PivotTableSuggestion')
        for ($n = 0; $n -lt 1200 -and $sync.go; $n++) { Start-Sleep -Milliseconds 30 }
        $now = $sync.captions -join "`n"
        if ($sync.problem) { "$($list.name): $($sync.problem)" }
        elseif ($now -eq ($list.captions -join "`n")) { $asExpected++ }
        else { "$($list.name): now $($sync.captions -join '; ')" }
        [void]$sheet.Delete()
    }
} finally {
    $sync.stop = $true
    if ($reader) { try { [void]$reader.EndInvoke($running) } catch { }; $reader.Dispose() }
    Stop-OwnExcel $excel
}
"$asExpected of $($lists.Count) as the file has them"
