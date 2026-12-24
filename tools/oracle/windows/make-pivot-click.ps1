# Has Excel for Windows write a formula by clicking: with `=` typed in a
# cell beside the corpus's pivot table, arranged in several ways, each of
# some cells of the table is reached with the arrows and entered, and the
# formula Excel wrote (GETPIVOTDATA or a reference) is read back:
#
#   pwsh tools/oracle/windows/make-pivot-click.ps1 [-Out dir]
#
#   pivot-click-*.xlsx  the tables, one for each arrangement
#   pivot-click.txt     file, cell, formula and what the formula shows
#
# Excel says these formulas in no other way, so this takes the keyboard:
# its Excel is shown and brought to the front, and each key is sent only
# while that Excel is in front. Leave the machine alone while it runs; a
# cell it could not reach says so in place of a formula.
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_cells_picked_in_a_formula_match_excel` in
# crates/zcel_io/tests/excel_oracle.rs compares zcel's formulas. Scrub the
# files with scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$Corpus = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus\pivot.xlsx")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace ZcelClick -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);
'@

# Excel rejects calls while it is busy (refreshing after an open); retry.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A|null-valued') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
$x = Start-OwnExcel -Seconds 900
$Home_ = 'L20'
$no = [Type]::Missing
$lines = [Collections.Generic.List[string]]::new()

# Whether the Excel started here is in front, brought there if it can be.
function Test-Front {
    for ($i = 0; $i -lt 20; $i++) {
        [uint32] $owner = 0
        [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([ZcelClick.User]::GetForegroundWindow(), [ref] $owner)
        if ($owner -eq $OwnExcelPid) { return $true }
        try { [void] (New-Object -ComObject WScript.Shell).AppActivate([int] $OwnExcelPid) } catch {}
        [void] [ZcelClick.User]::SetForegroundWindow([IntPtr] $x.Hwnd)
        Start-Sleep -Milliseconds 250
    }
    $false
}

# The formula written for cell `$to` of `$ws`, and what it shows.
function Read-Click($ws, [string] $to) {
    $target = Busy { , $ws.Range($to) }
    $from = Busy { , $ws.Range($Home_) }
    Busy { $from.Clear() } | Out-Null
    Busy { $from.Select() } | Out-Null
    $down = $target.Row - $from.Row
    $right = $target.Column - $from.Column
    $keys = @('=')
    if ($down) { $keys += "{$($down -gt 0 ? 'DOWN' : 'UP') $([Math]::Abs($down))}" }
    if ($right) { $keys += "{$($right -gt 0 ? 'RIGHT' : 'LEFT') $([Math]::Abs($right))}" }
    foreach ($key in $keys + '{ENTER}') {
        if (-not (Test-Front)) { return "(not in front)`t" }
        [System.Windows.Forms.SendKeys]::SendWait($key)
        Start-Sleep -Milliseconds 120
    }
    Start-Sleep -Milliseconds 250
    "$(Busy { $from.Formula })`t$(Busy { $from.Text })"
}

# The table arranged by `$rows` and `$cols` (as it stands with neither),
# then by `$more`, and the cells `$cells` clicked.
function Click-Case([string] $name, [string[]] $cells, $rows, $cols, [scriptblock] $more) {
    $wb = Busy { $x.Workbooks.Open($Corpus, 0, $true) }
    $ws = Busy { $wb.Worksheets.Item('Pivot') }
    $data = Busy { $wb.Worksheets.Item('Data') }
    $pt = Busy { $ws.PivotTables(1) }
    # A column of dates and one of numbers beside the corpus's data.
    $dates = '2024,1,15', '2024,2,20', '2024,2,3', '2024,5,28', '2024,7,4', '2024,8,19',
        '2025,1,1', '2025,1,24', '2025,2,9', '2025,3,14', '2025,6,30', '2025,6,11'
    Busy { $data.Range('F1').Formula = 'Date' }
    Busy { $data.Range('G1').Formula = 'Size' }
    for ($i = 0; $i -lt 12; $i++) {
        Busy { $data.Cells.Item($i + 2, 6).Formula = "=DATE($($dates[$i]))" }
        Busy { $data.Cells.Item($i + 2, 6).NumberFormat = 'm/d/yyyy' }
        Busy { $data.Cells.Item($i + 2, 7).Formula = "$((1.5, 2, 1.5, 10)[$i % 4])" }
    }
    Busy { $pt.ChangePivotCache($wb.PivotCaches().Create(1, 'Data!R1C1:R13C7')) }
    if ($null -ne $rows -or $null -ne $cols) {
        foreach ($f in 'Region', 'Product', 'Quarter') { Busy { $pt.PivotFields($f).Orientation = 0 } }
        foreach ($axis in @(1, $rows), @(2, $cols)) {
            foreach ($f in $axis[1]) { Busy { $pt.PivotFields($f).Orientation = $axis[0] } }
        }
    }
    if ($more) { . $more }
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $x.Visible = $true }
    Busy { $ws.Activate() }
    foreach ($cell in $cells) { $lines.Add("pivot-click-$name`t$cell`t$(Read-Click $ws $cell)") }
    Busy { $ws.Range($Home_).Clear() } | Out-Null
    $file = "$Out\pivot-click-$name.xlsx"
    if (Test-Path $file) { Remove-Item $file }
    Busy { $wb.SaveCopyAs($file) }
    Busy { $wb.Close($false) }
    $name
}
function Add-Units { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null }
# Groups field `$field` from its first item, `$by` at a time or by the
# periods `$periods` (seconds to years).
function Set-Groups([string] $field, $start = $true, $end = $true, $by = $no, $periods = $no) {
    $first = Busy { , $pt.PivotFields($field).DataRange.Cells(1) }
    Busy { $first.Group($start, $end, $by, $periods) } | Out-Null
}

try {
    Click-Case 'compact' 'B5', 'B8', 'C6', 'D6', 'D5', 'B17', 'D17', 'A5', 'C4'
    Click-Case 'tabular' 'C5', 'C8', 'E8', 'C17', 'E17', 'A6', 'B8' -more { Busy { $pt.RowAxisLayout(1) } }
    Click-Case 'values' 'B6', 'C6', 'B7', 'F7', 'G7', 'F20', 'G20', 'B20' -more { Add-Units }
    Click-Case 'values-alone' 'B5', 'C5', 'C8' @('Region') @() { Add-Units }
    Click-Case 'values-down' 'B6', 'B7', 'D7', 'B5', 'B14', 'D15' @('Region') @('Quarter') {
        Add-Units
        Busy { $pt.DataPivotField.Orientation = 1 }
    }
    Click-Case 'one' 'B4', 'B7' @('Region') @()
    Click-Case 'number' 'B5', 'B6', 'B7', 'E5' @('Size') @('Region')
    Click-Case 'dates' 'B5', 'C5', 'E6', 'B17' @('Date') @('Region')
    Click-Case 'months' 'B4', 'B5', 'B6', 'B7' @('Date') @() {
        Set-Groups 'Date' -periods ([object[]] @($false, $false, $false, $false, $true, $true, $true))
    }
    Click-Case 'ranges' 'B5', 'C6', 'D5' @('Units') @('Quarter') { Set-Groups 'Units' 1 12 4 }
    Click-Case 'functions' 'B9', 'B10', 'D9', 'B6' -more {
        $which = @($false) * 12
        $which[1] = $which[3] = $true
        Busy { $pt.PivotFields('Region').Subtotals = [object[]] $which }
    }
    Click-Case 'collapsed' 'B5', 'D5', 'B7' -more {
        Busy { $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false }
    }
    Click-Case 'twice' 'B6', 'C6', 'F6' -more {
        Busy { $pt.AddDataField($pt.PivotFields('Amount'), 'Biggest', -4136) } | Out-Null
    }
    Click-Case 'page' 'B5', 'E5', 'D6', 'B1' @('Region') @('Product') {
        Busy { $pt.PivotFields('Quarter').Orientation = 3 }
        Busy { $pt.PivotFields('Quarter').CurrentPage = 'Q1' }
    }
    Click-Case 'calc' 'B5', 'C5', 'B8', 'C9' @('Region') @() {
        Busy { $pt.CalculatedFields().Add('Twice', '=Amount*2') } | Out-Null
        Busy { $pt.AddDataField($pt.PivotFields('Twice'), 'Sum of Twice', -4157) } | Out-Null
        Busy { $pt.PivotFields('Region').CalculatedItems().Add('Both', '=North+South') } | Out-Null
    }
    Click-Case 'classic' 'C5', 'E8', 'C8' -more {
        Busy { $pt.InGridDropZones = $true }
        Busy { $pt.RowAxisLayout(1) }
    }
    $said = '# The formula Excel for Windows wrote for a cell of a PivotTable reached',
        '# with the arrows while a formula was typed, and what the formula then',
        '# showed: file, cell, formula, value. Made by make-pivot-click.ps1.'
    [IO.File]::WriteAllText("$Out\pivot-click.txt", (($said + $lines) -join "`n") + "`n")
}
finally { Stop-OwnExcel $x }
