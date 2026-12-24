# Has Excel for Windows lay the corpus's pivot table out in its classic
# layout (InGridDropZones), and with several value fields under the row
# "Values" or without it (ShowValuesRow), and save each, refreshed:
#
#   pwsh tools/oracle/windows/make-pivot-classic.ps1 [-Out dir]
#
#   pivot-classic-*.xlsx     the classic layout: which fields are on the
#                            rows, columns, filters and values, and in which
#                            form, as the calls below say
#   pivot-values-row-*.xlsx  two value fields in each form (compact, outline,
#                            tabular), with the row and without
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` in crates/zcel_io/tests/excel_oracle.rs
# refreshes each in zcel and compares. Scrub the files with scrub.py before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$Corpus = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus\pivot.xlsx")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"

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
$x = Start-OwnExcel -Seconds 550

$Compact = 0; $Tabular = 1; $Outline = 2
# Saves `$name` with `$rows`, `$cols` and `$pages` on the table, one value
# field or two (`$units`), in `$form`, `$more` done to it last.
function State(
    [string] $name, [string[]] $rows = @(), [string[]] $cols = @(), [string[]] $pages = @(),
    [switch] $units, [int] $form = $Tabular, [switch] $flat, [scriptblock] $more
) {
    $wb = Busy { $x.Workbooks.Open($Corpus, 0, $true) }
    $pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
    foreach ($f in 'Region', 'Product', 'Quarter') { Busy { $pt.PivotFields($f).Orientation = 0 } }
    foreach ($axis in @(1, $rows), @(2, $cols), @(3, $pages)) {
        $n = 1
        foreach ($f in $axis[1]) {
            Busy { $pt.PivotFields($f).Orientation = $axis[0] }
            Busy { $pt.PivotFields($f).Position = $n }
            $n++
        }
    }
    if ($units) { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null }
    if (-not $flat) { Busy { $pt.InGridDropZones = $true } }
    Busy { $pt.RowAxisLayout($form) }
    if ($more) { . $more }
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $wb.SaveCopyAs("$Out\$name.xlsx") }
    Busy { $wb.Close($false) }
    "$name.xlsx"
}
$NoHeads = { Busy { $pt.DisplayFieldCaptions = $false } }
$NoData = { Busy { $pt.DataFields(1).Orientation = 0 } }
$DataRows = { Busy { $pt.DataPivotField.Orientation = 1 } }

try {
    foreach ($form in @('compact', $Compact), @('outline', $Outline), @('tabular', $Tabular)) {
        State "pivot-classic-$($form[0])" Region, Product Quarter -form $form[1]
        State "pivot-classic-$($form[0])-nocols" Region, Product -form $form[1]
        State "pivot-values-row-$($form[0])" Region -units -flat -form $form[1]
        State "pivot-values-row-$($form[0])-off" Region -units -flat -form $form[1] -more { Busy { $pt.ShowValuesRow = $false } }
    }
    State 'pivot-values-row-noheads' Region -units -flat -more $NoHeads
    State 'pivot-values-row-norows' -units -flat
    State 'pivot-classic-norows' -cols Quarter
    State 'pivot-classic-value'
    State 'pivot-classic-cols2' Region Quarter, Product
    State 'pivot-classic-page' Region -pages Quarter
    State 'pivot-classic-values' Region -units
    State 'pivot-classic-values-page' Region -pages Quarter, Product -units
    State 'pivot-classic-values-norows' -units
    State 'pivot-classic-values-cols' Region Quarter -units
    State 'pivot-classic-values-cols-norows' -cols Quarter -units
    State 'pivot-classic-values-down' Region Quarter -units -more $DataRows
    State 'pivot-classic-values-down-nocols' Region -units -more $DataRows
    State 'pivot-classic-values-down-norows' -units -more $DataRows
    State 'pivot-classic-values-down-cols' -cols Quarter -units -more $DataRows
    State 'pivot-classic-noheads' Region, Product Quarter -more $NoHeads
    State 'pivot-classic-noheads-nocols' Region -more $NoHeads
    State 'pivot-classic-noheads-values' Region -units -more $NoHeads
    State 'pivot-classic-noheads-values-cols' Region Quarter -units -more $NoHeads
    State 'pivot-classic-nodata' Region, Product Quarter -more $NoData
    State 'pivot-classic-nodata-rows' Region -more $NoData
    State 'pivot-classic-nodata-rows2' Region, Product -more $NoData
    State 'pivot-classic-nodata-cols' -cols Quarter -more $NoData
    State 'pivot-classic-nodata-page' -pages Quarter -more $NoData
    State 'pivot-classic-empty' -more { Busy { $pt.ClearTable() } }
} finally {
    Stop-OwnExcel $x
}
