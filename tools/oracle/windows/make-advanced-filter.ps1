# Has Excel for Windows make the advanced filter fixture in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#
#   pwsh tools/oracle/windows/make-advanced-filter.ps1 [-Out dir]
#
#   advanced-filter.xlsx   "Filtered": a list in A1:B9 filtered in place
#                          by Data > Advanced with the criteria in D1:D2
#                          (Amount over 40), which hides four of its rows.
#                          "Cleared 2": the same list filtered and then
#                          cleared (Data > Clear), which Excel still
#                          remembers the list of. "Auto": an AutoFilter,
#                          whose range is the sheet's filter database.
#
# and, with -Check, has Excel open files zcel saved from it and clear the
# filter on "Filtered" (Worksheet.ShowAllData), which Excel refuses when a
# sheet is not in filter mode. Exits 1 unless every row shows afterwards.
#
#   pwsh tools/oracle/windows/make-advanced-filter.ps1 -Check saved.xlsx [...]
#
# `an_advanced_filter_survives_a_load_and_save` in
# crates/zcel_io/tests/structure.rs holds the round trip.
#
# The file carries the name of the account that ran Excel: scrub it with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
[CmdletBinding(PositionalBinding = $false)]
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [switch] $Check,
    [Parameter(ValueFromRemainingArguments)] [string[]] $Files
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace AdvancedFilter -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[AdvancedFilter.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false
$failures = 0

# A list of names and amounts in A1:B9 and criteria in D1:D2.
function Source($ws) {
    $ws.Range('A1').Value2 = 'Name'
    $ws.Range('B1').Value2 = 'Amount'
    for ($i = 1; $i -le 8; $i++) {
        $ws.Cells($i + 1, 1).Value2 = "item $i"
        $ws.Cells($i + 1, 2).Value2 = $i * 10
    }
    $ws.Range('D1').Value2 = 'Amount'
    $ws.Range('D2').Value2 = '>40'
}

try {
    if ($Check) {
        foreach ($file in $Files) {
            $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($file), 0, $true)
            $ws = $wb.Sheets('Filtered')
            $mode = $ws.FilterMode
            $hidden = @(2..9 | Where-Object { $ws.Rows($_).Hidden }).Count
            $cleared = $true
            try { $ws.ShowAllData() } catch { $cleared = $false }
            $left = @(1..12 | Where-Object { $ws.Rows($_).Hidden }).Count
            $ok = $mode -and $cleared -and $hidden -gt 0 -and $left -eq 0
            if (-not $ok) { $failures++ }
            '{0,-8} {1,-32} filter mode {2}, {3} rows hidden, cleared {4}, {5} hidden after' -f $(if ($ok) { 'OK' } else { 'FAILED' }),
                (Split-Path $file -Leaf), $mode, $hidden, $cleared, $left
            $wb.Close($false)
        }
    } else {
        New-Item -ItemType Directory -Force $Out | Out-Null
        $m = [Type]::Missing
        $wb = $x.Workbooks.Add()
        while ($wb.Sheets.Count -lt 3) { $wb.Sheets.Add($m, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
        while ($wb.Sheets.Count -gt 3) { $wb.Sheets($wb.Sheets.Count).Delete() }
        $ws = $wb.Sheets(1); $ws.Name = 'Filtered'
        Source $ws
        # xlFilterInPlace
        $ws.Range('A1:B9').AdvancedFilter(1, $ws.Range('D1:D2'), $m, $false) | Out-Null
        $ws = $wb.Sheets(2); $ws.Name = 'Cleared 2'
        Source $ws
        $ws.Range('A1:B9').AdvancedFilter(1, $ws.Range('D1:D2'), $m, $false) | Out-Null
        $ws.ShowAllData()
        $ws = $wb.Sheets(3); $ws.Name = 'Auto'
        Source $ws
        $ws.Range('A1:B9').AutoFilter(2, '>40') | Out-Null
        $wb.SaveAs("$Out\advanced-filter.xlsx", 51)
        $wb.Close($false)
        'advanced-filter.xlsx'
    }
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
if ($failures) { exit 1 }
