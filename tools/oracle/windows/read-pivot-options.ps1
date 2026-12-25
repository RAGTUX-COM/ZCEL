# Opens in Excel each table zcel saved with its PivotTable Options put back
# (`write_pivot_options_for_excel` in crates/zcel_io/tests/pivot_options.rs)
# and compares its settings, merged labels and cells with those of the file
# Excel made (make-pivot-options.ps1):
#
#   pwsh tools/oracle/windows/read-pivot-options.ps1 dir [-Like name]
#
# Excel opens every file with its alerts on, so a file it would repair stops
# the script. It refreshes each on opening, as zcel asks it to.
# PowerShell 7 and a desktop Excel.
param([Parameter(Mandatory)] [string] $Dir, [string] $Like = '*')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Made = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Settings = 'MergeLabels', 'CompactRowIndent', 'PageFieldOrder', 'PageFieldWrapCount',
    'DisplayErrorString', 'ErrorString', 'DisplayNullString', 'NullString', 'PreserveFormatting',
    'SortUsingCustomLists', 'DisplayContextTooltips', 'PrintDrillIndicators',
    'RepeatItemsOnEachPrintedPage', 'PrintTitles', 'EnableDrilldown', 'SaveData',
    'RowGrand', 'ColumnGrand', 'AlternativeText', 'Summary'

function Told([string] $file) {
    $wb = $x.Workbooks.Open($file, 0, $true)
    try {
        $ws = $wb.Worksheets.Item('Pivot')
        $pt = $ws.PivotTables(1)
        foreach ($s in $Settings) { "$s = $($pt.$s)" }
        "MissingItemsLimit = $($pt.PivotCache().MissingItemsLimit)"
        "Range = $($pt.TableRange2.Address())"
        $merged = [Collections.Generic.HashSet[string]]::new()
        foreach ($c in $pt.TableRange2.Cells) {
            if ($c.MergeCells) { [void] $merged.Add($c.MergeArea.Address()) }
            "$($c.Address($false, $false)) = $($c.Text)"
        }
        "Merged = $($merged -join ' ')"
    } finally { $wb.Close($false) }
}

$x = Start-OwnExcel -Seconds 540
$bad = 0
try {
    $x.DisplayAlerts = $true
    foreach ($f in Get-ChildItem "$Dir\pivot-options-*.xlsx" | Where-Object BaseName -Like $Like) {
        $excel = @(Told "$Made\$($f.Name)")
        $ours = @(Told $f.FullName)
        $diff = @(Compare-Object $excel $ours)
        if ($diff.Count) {
            $bad++
            "$($f.BaseName): DIFFERENT"
            $diff | ForEach-Object { "  $($_.SideIndicator -eq '<=' ? 'excel' : 'zcel ') $($_.InputObject)" }
        } else { "$($f.BaseName): same" }
    }
} finally { Stop-OwnExcel }
"$bad different"
if ($bad) { exit 1 }
