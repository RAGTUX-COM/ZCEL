# Opens in Excel each table zcel saved with its PivotTable Options put back
# (`write_pivot_options_for_excel` in crates/zcel_io/tests/pivot_options.rs)
# and compares its settings, merged labels and cells with those of the file
# Excel made (make-pivot-options.ps1):
#
#   pwsh tools/oracle/windows/read-pivot-options.ps1 dir [-Like name]
#
# Excel stays hidden with its alerts off, where it refuses a file it would
# repair rather than ask on the desktop: such a file is reported as REFUSED.
# It refreshes each on opening, as zcel asks it to.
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

$x = Start-OwnExcel -Seconds 1800
$bad = 0
try {
    # `new-` files hold the same table made afresh by zcel, with a cache of
    # its own.
    foreach ($f in Get-ChildItem "$Dir\*pivot-options-*.xlsx" | Where-Object { $_.BaseName -like $Like -and $_.Name -notlike 'plain-*' }) {
        $excel = @(Told "$Made\$($f.Name -replace '^new-')")
        try { $ours = @(Told $f.FullName) }
        catch { $bad++; "$($f.BaseName): REFUSED $($_.Exception.Message)"; continue }
        $diff = @(Compare-Object $excel $ours)
        if ($diff.Count) {
            $bad++
            "$($f.BaseName): DIFFERENT"
            $diff | ForEach-Object { "  $($_.SideIndicator -eq '<=' ? 'excel' : 'zcel ') $($_.InputObject)" }
        } else { "$($f.BaseName): same" }
    }
    # With a new table's options there is nothing of Excel's to compare
    # with: these are to open, and to show a table.
    foreach ($f in Get-ChildItem "$Dir\plain-pivot-options-*.xlsx" | Where-Object BaseName -Like $Like) {
        try { $null = @(Told $f.FullName); "$($f.BaseName): opens" }
        catch { $bad++; "$($f.BaseName): REFUSED $($_.Exception.Message)" }
    }
} finally { Stop-OwnExcel $x }
"$bad different"
if ($bad) { exit 1 }
